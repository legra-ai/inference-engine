//! The texts of all terms, by identifier.
//!
//! Terms are numbered in the order in which they first occur, and neighbours in
//! that order usually look alike. Each text is stored as the length of the prefix
//! that it shares with one of the three texts before it, and the rest. A chunk of
//! 16 texts can be read without any other, and chunks are grouped in segments that
//! go to disk as a whole when memory is short.
use super::{
    Env,
    disk::{Extent, ScratchFile},
    run::Held,
};
use crate::cli::id::Id;
use std::{
    io,
    sync::{Arc, Mutex, PoisonError, RwLock},
};

const CHUNK_TERMS: usize = 16;
const REFERENCES: usize = 3;
const SEGMENT_BYTES: usize = 32 * 1024;

fn malformed() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "malformed scratch dictionary")
}

enum Place {
    Memory(Arc<Held>),
    File(Arc<ScratchFile>, u64, u32),
}
struct Segment {
    /// Number of the first chunk.
    first: u64,
    place: Place,
}
/// The segment that still grows.
#[derive(Default)]
struct Open {
    first: u64,
    data: Vec<u8>,
    /// Where each chunk starts.
    starts: Vec<u32>,
    /// Texts of the last chunk, to refer to.
    chunk: Chunk,
}

/// Decoded texts of one chunk.
#[derive(Default)]
struct Chunk {
    bytes: Vec<u8>,
    ends: Vec<u32>,
}
impl Chunk {
    fn clear(&mut self) {
        self.bytes.clear();
        self.ends.clear();
    }
    fn len(&self) -> usize {
        self.ends.len()
    }
    fn get(&self, index: usize) -> &[u8] {
        let start = if index == 0 { 0 } else { self.ends[index - 1] };
        &self.bytes[start as usize..self.ends[index] as usize]
    }
    fn push(&mut self, text: &[u8]) {
        self.bytes.extend_from_slice(text);
        self.ends.push(self.bytes.len() as u32);
    }
    /// Append a text to `out` in its short form, and to this chunk.
    fn encode(&mut self, text: &[u8], out: &mut Vec<u8>) {
        let (mut best, mut shared) = (0, 0);
        for back in 0..REFERENCES.min(self.len()) {
            let other = self.get(self.len() - 1 - back);
            let same = other.iter().zip(text).take_while(|(a, b)| a == b).count();
            if same > shared {
                (best, shared) = (back, same);
            }
        }
        varint(out, (shared * REFERENCES + best) as u64);
        varint(out, (text.len() - shared) as u64);
        out.extend_from_slice(&text[shared..]);
        self.push(text);
    }
    fn decode(&mut self, data: &[u8]) -> io::Result<()> {
        self.clear();
        let mut at = 0;
        while at < data.len() && self.len() < CHUNK_TERMS {
            let head = read_varint(data, &mut at)? as usize;
            let length = read_varint(data, &mut at)? as usize;
            let rest = data.get(at..at + length).ok_or_else(malformed)?;
            at += length;
            let shared = head / REFERENCES;
            if shared > 0 {
                let index = self.len().checked_sub(1 + head % REFERENCES);
                let index = index.ok_or_else(malformed)?;
                let start = if index == 0 { 0 } else { self.ends[index - 1] } as usize;
                if start + shared > self.ends[index] as usize {
                    return Err(malformed());
                }
                self.bytes.extend_from_within(start..start + shared);
            }
            self.push(rest);
        }
        Ok(())
    }
}
fn varint(out: &mut Vec<u8>, mut n: u64) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}
fn read_varint(data: &[u8], at: &mut usize) -> io::Result<u64> {
    let mut n = 0;
    for shift in (0..64).step_by(7) {
        let byte = *data.get(*at).ok_or_else(malformed)?;
        *at += 1;
        n |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Ok(n);
        }
    }
    Err(malformed())
}

type Cached = Option<(u64, Arc<Extent>)>;

/// The texts of a run. Appending is for one task, reading for any number.
pub(super) struct Texts {
    env: Arc<Env>,
    segments: RwLock<Vec<Segment>>,
    open: RwLock<Open>,
    file: tokio::sync::Mutex<Option<Arc<ScratchFile>>>,
    /// Segments read back from disk lately, each in the slot of its number.
    // bounded: a fixed number of slots of about SEGMENT_BYTES.
    cache: Box<[Mutex<Cached>]>,
}
impl Texts {
    pub fn new(env: &Arc<Env>) -> Self {
        let slots = (env.budget.working() / 8 / SEGMENT_BYTES as u64).max(8) as usize;
        Self {
            env: env.clone(),
            segments: RwLock::default(),
            open: RwLock::default(),
            file: tokio::sync::Mutex::new(None),
            cache: (0..slots).map(|_| Mutex::new(None)).collect(),
        }
    }
    /// Add the text of the next term. The caller seals now and then.
    pub fn append(&self, text: &str) {
        let mut open = self.open.write().unwrap_or_else(PoisonError::into_inner);
        let open = &mut *open;
        if open.starts.is_empty() || open.chunk.len() == CHUNK_TERMS {
            open.starts.push(open.data.len() as u32);
            open.chunk.clear();
        }
        open.chunk.encode(text.as_bytes(), &mut open.data);
    }
    /// Close full segments: keep them in memory, or write them out.
    pub async fn seal(&self) -> io::Result<()> {
        loop {
            // Only this task appends, so nothing changes between the two locks.
            let (first, chunks, bytes) = {
                let open = self.open.read().unwrap_or_else(PoisonError::into_inner);
                // The last chunk can still grow.
                let complete = open.starts.len().saturating_sub(1);
                let chunks =
                    open.starts[..complete].partition_point(|s| (*s as usize) < SEGMENT_BYTES);
                if open.data.len() < SEGMENT_BYTES || chunks == 0 {
                    return Ok(());
                }
                let end = open.starts[chunks] as usize;
                let mut bytes = Vec::with_capacity(end + 4 * chunks + 4);
                bytes.extend_from_slice(&open.data[..end]);
                for start in &open.starts[..chunks] {
                    bytes.extend_from_slice(&start.to_le_bytes());
                }
                bytes.extend_from_slice(&(end as u32).to_le_bytes());
                (open.first, chunks, bytes)
            };
            let place = self.place(bytes).await?;
            let mut open = self.open.write().unwrap_or_else(PoisonError::into_inner);
            let mut segments = self
                .segments
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            segments.push(Segment { first, place });
            let end = open.starts[chunks];
            open.data.drain(..end as usize);
            open.starts.drain(..chunks);
            for start in &mut open.starts {
                *start -= end;
            }
            open.first += chunks as u64;
        }
    }
    async fn place(&self, bytes: Vec<u8>) -> io::Result<Place> {
        let count = bytes.len() as u64;
        if !self.env.budget.has_room(count) && self.env.disk.is_usable() {
            let mut file = self.file.lock().await;
            let file = match &*file {
                Some(file) => file.clone(),
                None => file.insert(self.env.disk.create().await?).clone(),
            };
            match file.append(bytes.clone()).await {
                Ok(offset) => return Ok(Place::File(file, offset, count as u32)),
                Err(error) if error.kind() == io::ErrorKind::StorageFull => {
                    self.env.disk.fill(&error);
                }
                Err(error) => return Err(error),
            }
        }
        if !self.env.budget.has_room(count) {
            self.env.budget.emergency(count)?;
        }
        Ok(Place::Memory(Arc::new(Held::new(&self.env, bytes.into()))))
    }
    /// Bytes of all texts in their stored form, in memory and on disk.
    pub fn stored(&self) -> [u64; 2] {
        let segments = self.segments.read().unwrap_or_else(PoisonError::into_inner);
        let mut sums = [0, 0];
        for segment in &*segments {
            match &segment.place {
                Place::Memory(held) => sums[0] += held.bytes.len() as u64,
                Place::File(_, _, bytes) => sums[1] += u64::from(*bytes),
            }
        }
        let open = self.open.read().unwrap_or_else(PoisonError::into_inner);
        sums[0] += open.data.len() as u64;
        sums
    }

    async fn load(&self, number: u64, into: &mut Chunk) -> io::Result<()> {
        enum Found {
            Memory(Arc<Held>),
            File(Arc<ScratchFile>, u64, u32),
        }
        let (first, found) = {
            let open = self.open.read().unwrap_or_else(PoisonError::into_inner);
            if let Some(index) = number.checked_sub(open.first) {
                let index = index as usize;
                let start = *open.starts.get(index).ok_or_else(malformed)? as usize;
                let end = open
                    .starts
                    .get(index + 1)
                    .map_or(open.data.len(), |e| *e as usize);
                return into.decode(&open.data[start..end]);
            }
            let segments = self.segments.read().unwrap_or_else(PoisonError::into_inner);
            let index = segments.partition_point(|s| s.first <= number);
            let segment = &segments[index.checked_sub(1).ok_or_else(malformed)?];
            let found = match &segment.place {
                Place::Memory(held) => Found::Memory(held.clone()),
                Place::File(file, offset, bytes) => Found::File(file.clone(), *offset, *bytes),
            };
            (segment.first, found)
        };
        let index = (number - first) as usize;
        match found {
            Found::Memory(held) => Self::decode(&held.bytes, index, into),
            Found::File(file, offset, bytes) => {
                let slot = &self.cache[(first as usize / 7) % self.cache.len()];
                let cached = slot.lock().unwrap_or_else(PoisonError::into_inner).clone();
                let extent = match cached {
                    Some((known, extent)) if known == first => extent,
                    _ => {
                        let extent = Arc::new(file.read(offset, bytes as usize).await?);
                        *slot.lock().unwrap_or_else(PoisonError::into_inner) =
                            Some((first, extent.clone()));
                        extent
                    }
                };
                Self::decode(&extent, index, into)
            }
        }
    }
    fn decode(bytes: &[u8], index: usize, into: &mut Chunk) -> io::Result<()> {
        let word = |at: usize| -> io::Result<usize> {
            let word = bytes.get(at..at + 4).ok_or_else(malformed)?;
            Ok(u32::from_le_bytes(word.try_into().expect("four bytes")) as usize)
        };
        let table = word(bytes.len().checked_sub(4).ok_or_else(malformed)?)?;
        // The end of the last chunk is the word after the starts.
        let (start, end) = (word(table + 4 * index)?, word(table + 4 * index + 4)?);
        into.decode(bytes.get(start..end).ok_or_else(malformed)?)
    }
}

/// Reads texts, and keeps the last chunk: neighbours are often read together.
pub(super) struct TextReader {
    texts: Arc<Texts>,
    number: Option<u64>,
    chunk: Chunk,
}
impl TextReader {
    pub fn new(texts: &Arc<Texts>) -> Self {
        Self {
            texts: texts.clone(),
            number: None,
            chunk: Chunk::default(),
        }
    }
    /// The text of the term with this ordinal.
    pub async fn ordinal(&mut self, ordinal: u64) -> io::Result<&str> {
        let at = ordinal.checked_sub(1).ok_or_else(malformed)?;
        let (number, index) = (at / CHUNK_TERMS as u64, at as usize % CHUNK_TERMS);
        if self.number != Some(number) || index >= self.chunk.len() {
            self.number = None;
            self.texts.load(number, &mut self.chunk).await?;
            self.number = Some(number);
        }
        if index >= self.chunk.len() {
            return Err(io::Error::other("unknown scratch term identifier"));
        }
        std::str::from_utf8(self.chunk.get(index)).map_err(io::Error::other)
    }
    pub async fn get(&mut self, id: Id) -> io::Result<&str> {
        self.ordinal(id.ordinal()).await
    }
}
