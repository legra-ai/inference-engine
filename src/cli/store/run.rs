//! Immutable sorted runs of rows.
use super::{
    Env,
    block::{BLOCK_ROWS, Codec},
    disk::{Extent, ScratchFile},
    key::{Key, KeyRange, Order},
};
use std::{
    collections::HashMap,
    io,
    ops::Range,
    sync::{Arc, Mutex, PoisonError},
};
use tokio::{sync::OnceCell, task::JoinHandle};

/// Encoded bytes that a builder collects before it writes them.
const WRITE_BYTES: usize = 512 * 1024;

/// Memory that counts against the budget for as long as it lives.
pub(super) struct Held {
    pub bytes: Box<[u8]>,
    env: Arc<Env>,
}
impl Held {
    pub fn new(env: &Arc<Env>, bytes: Box<[u8]>) -> Self {
        env.budget.hold(bytes.len() as u64);
        Self {
            bytes,
            env: env.clone(),
        }
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        self.env.budget.release(self.bytes.len() as u64);
    }
}

enum Place {
    Memory(Box<Held>),
    File(Arc<ScratchFile>, u64),
}
/// One encoded block and its smallest key.
pub(in crate::cli) struct Block {
    pub first: Key,
    place: Place,
    bytes: u32,
    rows: u32,
}

/// A copy of some rows of a run in another key order, made on demand.
type Copies = Mutex<HashMap<(Order, Option<u64>), Arc<OnceCell<Arc<Run>>>>>;

/// Sorted distinct rows that never change.
///
/// Its block list is also its statistics: the number of blocks between two keys
/// estimates how many rows match a pattern without reading any.
#[derive(Default)]
pub(in crate::cli) struct Run {
    blocks: Vec<Block>,
    pub rows: u64,
    copies: Copies,
}
impl Run {
    pub fn new(blocks: Vec<Block>) -> Self {
        Self {
            rows: blocks.iter().map(|block| u64::from(block.rows)).sum(),
            blocks,
            copies: Mutex::default(),
        }
    }
    pub const fn is_empty(&self) -> bool {
        self.rows == 0
    }
    pub fn bytes(&self) -> u64 {
        self.blocks.iter().map(|b| u64::from(b.bytes)).sum()
    }
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }
    /// The copies that exist, for the statistics of the prototype.
    pub fn copied(&self) -> Vec<(Order, Arc<Self>)> {
        let copies = self.copies.lock().unwrap_or_else(PoisonError::into_inner);
        let made = copies
            .iter()
            .filter_map(|((order, _), run)| Some((*order, run.get()?.clone())));
        made.collect()
    }
    /// The blocks that can hold keys of a range.
    pub fn covering(&self, range: &KeyRange) -> Range<usize> {
        if range.is_empty() {
            return 0..0;
        }
        let end = self.blocks.partition_point(|b| b.first <= range.last);
        let start = self.blocks.partition_point(|b| b.first <= range.first);
        start.saturating_sub(1).min(end)..end
    }
    /// The rows of one predicate, or all, in another order.
    pub async fn ordered(
        self: &Arc<Self>,
        env: &Arc<Env>,
        order: Order,
        predicate: Option<u64>,
    ) -> io::Result<Arc<Self>> {
        if order == Order::Pos {
            return Ok(self.clone());
        }
        let cell = self
            .copies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry((order, predicate))
            .or_default()
            .clone();
        let copy = cell.get_or_try_init(|| async {
            let range = predicate.map_or(KeyRange::ALL, |p| KeyRange::prefix(&[p]));
            let mut sorter = super::sort::Sorter::new(env);
            let mut rows = RunCursor::new(self.clone(), range);
            while let Some(keys) = rows.next().await? {
                let keys = keys
                    .iter()
                    .map(|key| Key::new(order, key.triple(Order::Pos)));
                sorter.extend(keys).await?;
            }
            Ok::<_, io::Error>(Arc::new(sorter.finish(&[]).await?))
        });
        copy.await.cloned()
    }
}

/// Encodes sorted keys as the blocks of a run, in memory while there is room.
pub(super) struct RunBuilder {
    env: Arc<Env>,
    codec: Codec,
    keys: Vec<Key>,
    encoded: Vec<u8>,
    blocks: Vec<Block>,
    file: Option<Arc<ScratchFile>>,
    /// Blocks for the file that are not written yet: first key, bytes and rows.
    waiting: Vec<(Key, u32, u32)>,
    unwritten: Vec<u8>,
}
impl RunBuilder {
    pub fn new(env: &Arc<Env>) -> Self {
        Self {
            env: env.clone(),
            codec: Codec::default(),
            keys: Vec::new(),
            encoded: Vec::new(),
            blocks: Vec::new(),
            file: None,
            waiting: Vec::new(),
            unwritten: Vec::new(),
        }
    }
    pub async fn extend(&mut self, mut keys: &[Key]) -> io::Result<()> {
        while !keys.is_empty() {
            let (part, rest) = keys.split_at(keys.len().min(BLOCK_ROWS - self.keys.len()));
            self.keys.extend_from_slice(part);
            keys = rest;
            if self.keys.len() == BLOCK_ROWS {
                self.close().await?;
            }
        }
        Ok(())
    }
    async fn close(&mut self) -> io::Result<()> {
        let Some(first) = self.keys.first().copied() else {
            return Ok(());
        };
        self.codec.encode(&self.keys, &mut self.encoded);
        let (bytes, rows) = (self.encoded.len() as u32, self.keys.len() as u32);
        self.keys.clear();
        // Blocks go out in order: once some wait for the file, all others do.
        if self.waiting.is_empty() {
            let room = self.env.budget.has_room(u64::from(bytes));
            if room || !self.env.disk.is_usable() {
                return self.keep(first, bytes, rows);
            }
        }
        self.unwritten.extend_from_slice(&self.encoded);
        self.waiting.push((first, bytes, rows));
        if self.unwritten.len() >= WRITE_BYTES {
            self.write().await?;
        }
        Ok(())
    }
    fn keep(&mut self, first: Key, bytes: u32, rows: u32) -> io::Result<()> {
        if !self.env.budget.has_room(u64::from(bytes)) {
            self.env.budget.emergency(u64::from(bytes))?;
        }
        let held = Held::new(&self.env, self.encoded.as_slice().into());
        self.blocks.push(Block {
            first,
            place: Place::Memory(Box::new(held)),
            bytes,
            rows,
        });
        Ok(())
    }
    async fn write(&mut self) -> io::Result<()> {
        if self.waiting.is_empty() {
            return Ok(());
        }
        let bytes = std::mem::take(&mut self.unwritten);
        let written = async {
            let file = match &self.file {
                Some(file) => file.clone(),
                None => self.env.disk.create().await?,
            };
            let offset = file.append(bytes.clone()).await?;
            Ok::<_, io::Error>((file, offset))
        };
        match written.await {
            Ok((file, mut offset)) => {
                self.file = Some(file.clone());
                for (first, bytes, rows) in self.waiting.drain(..) {
                    let place = Place::File(file.clone(), offset);
                    offset += u64::from(bytes);
                    self.blocks.push(Block {
                        first,
                        place,
                        bytes,
                        rows,
                    });
                }
            }
            Err(error) if error.kind() == io::ErrorKind::StorageFull => {
                // Go on in memory for as long as that is possible.
                self.env.disk.fill(&error);
                let mut rest = bytes.as_slice();
                for (first, bytes, rows) in std::mem::take(&mut self.waiting) {
                    let (block, after) = rest.split_at(bytes as usize);
                    rest = after;
                    self.encoded.clear();
                    self.encoded.extend_from_slice(block);
                    self.keep(first, bytes, rows)?;
                }
            }
            Err(error) => return Err(error),
        }
        Ok(())
    }
    pub async fn finish(mut self) -> io::Result<Vec<Block>> {
        self.close().await?;
        self.write().await?;
        self.blocks.shrink_to_fit();
        Ok(self.blocks)
    }
}

/// Encoded blocks that one read fetched.
struct Fetched {
    blocks: Range<usize>,
    extent: Extent,
}

/// Reads the keys of a range of one run, block by block.
pub(super) struct RunCursor {
    run: Arc<Run>,
    range: KeyRange,
    blocks: Range<usize>,
    keys: Vec<Key>,
    /// The part of `keys` that is not consumed yet.
    window: Range<usize>,
    fetched: Option<Fetched>,
    /// The block that `keys` has.
    loaded: Option<usize>,
    /// The read after the current one, already on its way.
    ahead: Option<JoinHandle<io::Result<Fetched>>>,
}
impl RunCursor {
    pub fn new(run: Arc<Run>, range: KeyRange) -> Self {
        let blocks = run.covering(&range);
        Self::over(run, range, blocks)
    }
    /// Read only some of the blocks that cover a range.
    pub fn over(run: Arc<Run>, range: KeyRange, blocks: Range<usize>) -> Self {
        Self {
            run,
            range,
            blocks,
            keys: Vec::new(),
            window: 0..0,
            fetched: None,
            loaded: None,
            ahead: None,
        }
    }
    /// Read another range, without decoding the current block again.
    pub fn restart(&mut self, range: KeyRange) {
        self.blocks = self.run.covering(&range);
        self.range = range;
        self.window = 0..0;
    }
    /// The next keys of the range, from one block.
    pub async fn next(&mut self) -> io::Result<Option<&[Key]>> {
        self.window = 0..0;
        if !self.fill().await? {
            return Ok(None);
        }
        let window = std::mem::replace(&mut self.window, 0..0);
        Ok(Some(&self.keys[window]))
    }
    /// The keys that are read but not consumed.
    pub fn rest(&self) -> &[Key] {
        &self.keys[self.window.clone()]
    }
    pub fn consume(&mut self, count: usize) {
        self.window.start += count;
    }
    /// Read until there are unconsumed keys. `false` at the end of the range.
    pub async fn fill(&mut self) -> io::Result<bool> {
        while self.window.is_empty() {
            let Some(index) = self.blocks.next() else {
                return Ok(false);
            };
            self.load(index).await?;
            self.window = self.keys.partition_point(|key| *key < self.range.first)
                ..self.keys.partition_point(|key| *key <= self.range.last);
        }
        Ok(true)
    }
    /// Consume the keys below `key`. `false` if none is left.
    pub async fn seek(&mut self, key: Key) -> io::Result<bool> {
        loop {
            match self.rest().last() {
                Some(last) if *last >= key => {
                    let below = self.rest().partition_point(|k| *k < key);
                    self.consume(below);
                    return Ok(true);
                }
                _ => {
                    self.window = 0..0;
                    let block = self.run.blocks.partition_point(|b| b.first <= key);
                    let block = block.saturating_sub(1).min(self.blocks.end);
                    self.blocks.start = self.blocks.start.max(block);
                    if !self.fill().await? {
                        return Ok(false);
                    }
                }
            }
        }
    }
    async fn load(&mut self, index: usize) -> io::Result<()> {
        if self.loaded == Some(index) {
            return Ok(());
        }
        self.loaded = None;
        self.decode(index).await?;
        self.loaded = Some(index);
        Ok(())
    }
    async fn decode(&mut self, index: usize) -> io::Result<()> {
        let run = self.run.clone();
        let block = &run.blocks[index];
        if let Place::Memory(held) = &block.place {
            return held.env.disk.codecs.decode(&held.bytes, &mut self.keys);
        }
        if !self
            .fetched
            .as_ref()
            .is_some_and(|f| f.blocks.contains(&index))
        {
            let ready = match self.ahead.take() {
                Some(ahead) => {
                    let fetched = ahead.await.map_err(io::Error::other)??;
                    fetched.blocks.contains(&index).then_some(fetched)
                }
                None => None,
            };
            let sequential =
                ready.is_some() || self.fetched.as_ref().is_some_and(|f| f.blocks.end == index);
            let fetched = match ready {
                Some(fetched) => fetched,
                None => Self::fetch(run.clone(), index..self.blocks.end).await?,
            };
            let next = fetched.blocks.end;
            // The second read in a row starts reading ahead; a probe never does.
            if sequential
                && next < self.blocks.end
                && matches!(run.blocks[next].place, Place::File(..))
            {
                self.ahead = Some(tokio::spawn(Self::fetch(
                    run.clone(),
                    next..self.blocks.end,
                )));
            }
            self.fetched = Some(fetched);
        }
        let Place::File(file, _) = &block.place else {
            return Err(io::Error::other("a block is in memory or in a file"));
        };
        let fetched = self.fetched.as_ref().expect("just fetched");
        let before = &run.blocks[fetched.blocks.start..index];
        let start: usize = before.iter().map(|b| b.bytes as usize).sum();
        let bytes = fetched
            .extent
            .get(start..start + block.bytes as usize)
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        file.disk.codecs.decode(bytes, &mut self.keys)
    }
    /// Read neighbouring blocks of one file together, from the first of `blocks`.
    async fn fetch(run: Arc<Run>, blocks: Range<usize>) -> io::Result<Fetched> {
        let Place::File(file, offset) = &run.blocks[blocks.start].place else {
            return Err(io::Error::other("a block in memory needs no read"));
        };
        let most = file.disk.read_bytes;
        let mut length = 0;
        let mut end = blocks.start;
        while end < blocks.end {
            let block = &run.blocks[end];
            let follows = matches!(&block.place,
                Place::File(other, at) if Arc::ptr_eq(other, file) && *at == offset + length as u64);
            if !follows || (length > 0 && length + block.bytes as usize > most) {
                break;
            }
            length += block.bytes as usize;
            end += 1;
        }
        let extent = file.read(*offset, length).await?;
        Ok(Fetched {
            blocks: blocks.start..end,
            extent,
        })
    }
}
impl Drop for RunCursor {
    fn drop(&mut self) {
        if let Some(ahead) = &self.ahead {
            ahead.abort();
        }
    }
}
