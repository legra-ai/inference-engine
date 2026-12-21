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
    ops::Range,
    sync::{
        Arc, Mutex, OnceLock, PoisonError, RwLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};

const CHUNK_TERMS: usize = 16;
const REFERENCES: usize = 3;
const SEGMENT_BYTES: usize = 32 * 1024;

fn malformed() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "malformed scratch dictionary")
}

enum Place {
    Memory(Held),
    /// Where the segment is, its length, and its chunk starts, which stay in memory:
    /// one chunk can then be read without the others.
    File(Arc<ScratchFile>, u64, u32, Held),
}
/// The complete segments. Entries are only added, so reading needs no lock.
struct Segments {
    /// Part `n` has room for 64 << n segments.
    parts: [OnceLock<Box<[OnceLock<Segment>]>>; 26],
    count: AtomicUsize,
    /// Chunks in them: any chunk below is found without the open segment.
    chunks: AtomicU64,
}
impl Segments {
    const FIRST: usize = 64;
    fn new() -> Self {
        Self {
            parts: std::array::from_fn(|_| OnceLock::new()),
            count: AtomicUsize::new(0),
            chunks: AtomicU64::new(0),
        }
    }
    fn place(index: usize) -> (usize, usize) {
        let part = (index / Self::FIRST + 1).ilog2() as usize;
        (part, index - ((Self::FIRST << part) - Self::FIRST))
    }
    fn get(&self, index: usize) -> io::Result<&Segment> {
        let (part, at) = Self::place(index);
        let segment = self.parts[part].get().and_then(|part| part.get(at)?.get());
        segment.ok_or_else(malformed)
    }
    /// Add the next segment. One caller at a time.
    fn push(&self, segment: Segment, chunks: u64) {
        let index = self.count.load(Ordering::Relaxed);
        let (part, at) = Self::place(index);
        let room = || (0..Self::FIRST << part).map(|_| OnceLock::new()).collect();
        // The slot is free: segments are added in order, by one caller.
        let _ = self.parts[part].get_or_init(room)[at].set(segment);
        self.count.store(index + 1, Ordering::Release);
        self.chunks.store(chunks, Ordering::Release);
    }
    fn iter(&self) -> impl Iterator<Item = &Segment> {
        let count = self.count.load(Ordering::Acquire);
        (0..count).filter_map(|index| self.get(index).ok())
    }
    /// The segment with a chunk, which must be below `chunks`.
    fn of_chunk(&self, number: u64) -> io::Result<usize> {
        let (mut low, mut high) = (0, self.count.load(Ordering::Acquire));
        while low < high {
            let middle = usize::midpoint(low, high);
            if self.get(middle)?.first <= number {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low.checked_sub(1).ok_or_else(malformed)
    }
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
    /// The last chunk, which can still grow, and its texts to refer to.
    heads: Vec<u8>,
    rests: Vec<u8>,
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
    /// Append the short form of a text to `heads` and `rests`, and the text to this
    /// chunk. The heads of a chunk come first, so that few cache lines are read to
    /// find one text.
    fn encode(&mut self, text: &[u8], heads: &mut Vec<u8>, rests: &mut Vec<u8>) {
        let (mut best, mut shared) = (0, 0);
        for back in 0..REFERENCES.min(self.len()) {
            let other = self.get(self.len() - 1 - back);
            let same = other.iter().zip(text).take_while(|(a, b)| a == b).count();
            if same > shared {
                (best, shared) = (back, same);
            }
        }
        varint(heads, (shared * REFERENCES + best) as u64);
        varint(heads, (text.len() - shared) as u64);
        rests.extend_from_slice(&text[shared..]);
        self.push(text);
    }
}

/// The bytes of one encoded chunk.
enum Encoded {
    /// In a segment in memory, by its number.
    Segment(usize, Range<usize>),
    Extent(Arc<Extent>, Range<usize>),
    /// A copy of a chunk that can still grow.
    Open(Vec<u8>, usize),
}
impl Encoded {
    fn texts(&self) -> usize {
        match self {
            Self::Open(_, texts) => *texts,
            _ => CHUNK_TERMS,
        }
    }
    fn bytes<'a>(&'a self, texts: &'a Texts) -> io::Result<&'a [u8]> {
        let bytes = match self {
            Self::Segment(index, range) => match &texts.segments.get(*index)?.place {
                Place::Memory(held) => held.bytes.get(range.clone()),
                Place::File(..) => None,
            },
            Self::Extent(extent, range) => extent.get(range.clone()),
            Self::Open(bytes, _) => Some(bytes.as_slice()),
        };
        bytes.ok_or_else(malformed)
    }
}
/// How one text of a chunk is stored.
#[derive(Clone, Copy, Default)]
struct Piece {
    /// Bytes shared with the text that comes `back` texts before.
    shared: u32,
    back: u32,
    /// Where the other bytes are in the chunk.
    start: u32,
    length: u32,
}
/// Where the parts of the texts of one chunk are.
#[derive(Default)]
struct Pieces {
    pieces: [Piece; CHUNK_TERMS],
    count: usize,
}
impl Pieces {
    fn read(data: &[u8], count: usize) -> io::Result<Self> {
        let mut this = Self {
            count,
            ..Self::default()
        };
        let mut at = 0;
        for piece in &mut this.pieces[..count] {
            let head = read_varint(data, &mut at)? as usize;
            *piece = Piece {
                shared: (head / REFERENCES) as u32,
                back: (head % REFERENCES) as u32 + 1,
                start: 0,
                length: read_varint(data, &mut at)? as u32,
            };
        }
        for piece in &mut this.pieces[..count] {
            piece.start = at as u32;
            at += piece.length as usize;
        }
        if at == data.len() {
            Ok(this)
        } else {
            Err(malformed())
        }
    }
    /// Build one text. Its prefix is a part of an earlier one, whose own prefix can
    /// be a part of one before that; each byte is copied once.
    fn text(&self, data: &[u8], mut index: usize, out: &mut Vec<u8>) -> io::Result<()> {
        let last = self.pieces[..self.count].get(index).ok_or_else(malformed)?;
        let mut wanted = (last.shared + last.length) as usize;
        out.clear();
        out.resize(wanted, 0);
        while wanted > 0 {
            let piece = self.pieces[index];
            let shared = piece.shared as usize;
            if wanted > shared {
                let start = piece.start as usize;
                let count = wanted - shared;
                if count > piece.length as usize {
                    return Err(malformed());
                }
                out[shared..wanted].copy_from_slice(&data[start..start + count]);
                wanted = shared;
            }
            if wanted > 0 {
                index = index
                    .checked_sub(piece.back as usize)
                    .ok_or_else(malformed)?;
            }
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

/// A segment, and its bytes once a second chunk of it was wanted.
type Cached = Option<(u64, Option<Arc<Extent>>)>;

/// The texts of a run. Appending is for one task, reading for any number.
pub(super) struct Texts {
    env: Arc<Env>,
    segments: Segments,
    spilled: AtomicBool,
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
            segments: Segments::new(),
            spilled: AtomicBool::new(false),
            open: RwLock::default(),
            file: tokio::sync::Mutex::new(None),
            cache: (0..slots).map(|_| Mutex::new(None)).collect(),
        }
    }
    /// Add the text of the next term. The caller seals now and then.
    pub fn append(&self, text: &str) {
        let mut open = self.open.write().unwrap_or_else(PoisonError::into_inner);
        let open = &mut *open;
        open.chunk
            .encode(text.as_bytes(), &mut open.heads, &mut open.rests);
        if open.chunk.len() == CHUNK_TERMS {
            open.starts.push(open.data.len() as u32);
            open.data.append(&mut open.heads);
            open.data.append(&mut open.rests);
            open.chunk.clear();
        }
    }
    /// Whether some texts are on disk.
    pub fn is_spilled(&self) -> bool {
        self.spilled.load(Ordering::Relaxed)
    }
    /// Close full segments: keep them in memory, or write them out.
    pub async fn seal(&self) -> io::Result<()> {
        loop {
            // Only this task appends, so nothing changes between the two locks.
            let (first, chunks, bytes) = {
                let open = self.open.read().unwrap_or_else(PoisonError::into_inner);
                let chunks = open
                    .starts
                    .partition_point(|s| (*s as usize) < SEGMENT_BYTES);
                if open.data.len() < SEGMENT_BYTES || chunks == 0 {
                    return Ok(());
                }
                let end = open
                    .starts
                    .get(chunks)
                    .map_or(open.data.len(), |s| *s as usize);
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
            self.segments
                .push(Segment { first, place }, first + chunks as u64);
            let end = open.starts.get(chunks).copied();
            let end = end.unwrap_or(open.data.len() as u32);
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
            self.spilled.store(true, Ordering::Relaxed);
            let mut file = self.file.lock().await;
            let file = match &*file {
                Some(file) => file.clone(),
                None => file.insert(self.env.disk.create().await?).clone(),
            };
            match file.append(bytes.clone()).await {
                Ok(offset) => {
                    let table = Self::table(&bytes)?;
                    let starts = Held::new(&self.env, bytes[table..].into());
                    return Ok(Place::File(file, offset, count as u32, starts));
                }
                Err(error) if error.kind() == io::ErrorKind::StorageFull => {
                    self.env.disk.fill(&error);
                }
                Err(error) => return Err(error),
            }
        }
        if !self.env.budget.has_room(count) {
            self.env.budget.emergency(count)?;
        }
        Ok(Place::Memory(Held::new(&self.env, bytes.into())))
    }
    /// Bytes of all texts in their stored form, in memory and on disk.
    pub fn stored(&self) -> [u64; 2] {
        let mut sums = [0, 0];
        for segment in self.segments.iter() {
            match &segment.place {
                Place::Memory(held) => sums[0] += held.bytes.len() as u64,
                Place::File(_, _, bytes, _) => sums[1] += u64::from(*bytes),
            }
        }
        let open = self.open.read().unwrap_or_else(PoisonError::into_inner);
        sums[0] += (open.data.len() + open.heads.len() + open.rests.len()) as u64;
        sums
    }

    async fn load(&self, number: u64) -> io::Result<Encoded> {
        if number >= self.segments.chunks.load(Ordering::Acquire) {
            let open = self.open.read().unwrap_or_else(PoisonError::into_inner);
            // The segment can have been closed since.
            if let Some(index) = number.checked_sub(open.first) {
                let index = index as usize;
                if index == open.starts.len() {
                    // The heads of an incomplete chunk need its number of texts.
                    let mut bytes = open.heads.clone();
                    bytes.extend_from_slice(&open.rests);
                    return Ok(Encoded::Open(bytes, open.chunk.len()));
                }
                let start = *open.starts.get(index).ok_or_else(malformed)? as usize;
                let next = open.starts.get(index + 1);
                let end = next.map_or(open.data.len(), |e| *e as usize);
                return Ok(Encoded::Open(open.data[start..end].to_vec(), CHUNK_TERMS));
            }
        }
        let position = self.segments.of_chunk(number)?;
        let segment = self.segments.get(position)?;
        let index = (number - segment.first) as usize;
        let (file, offset, bytes, starts) = match &segment.place {
            Place::Memory(held) => {
                return Ok(Encoded::Segment(position, Self::chunk(&held.bytes, index)?));
            }
            Place::File(file, offset, bytes, starts) => (file, *offset, *bytes, starts),
        };
        let slot = &self.cache[position % self.cache.len()];
        let cached = slot.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let extent = match cached {
            Some((known, Some(extent))) if known == segment.first => extent,
            Some((known, None)) if known == segment.first => {
                let extent = Arc::new(file.read(offset, bytes as usize).await?);
                *slot.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some((segment.first, Some(extent.clone())));
                extent
            }
            // Terms in no special order: read no more than the chunk.
            _ => {
                *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some((segment.first, None));
                let range = Self::between(&starts.bytes, index)?;
                let length = range.len();
                let extent = file.read(offset + range.start as u64, length).await?;
                return Ok(Encoded::Extent(Arc::new(extent), 0..length));
            }
        };
        let range = Self::chunk(&extent, index)?;
        Ok(Encoded::Extent(extent, range))
    }
    /// Where a chunk of a segment is.
    fn chunk(bytes: &[u8], index: usize) -> io::Result<Range<usize>> {
        Self::between(&bytes[Self::table(bytes)?..], index)
    }
    /// Where the chunk starts of a segment begin.
    fn table(bytes: &[u8]) -> io::Result<usize> {
        let last = bytes.len().checked_sub(4).ok_or_else(malformed)?;
        let table = Self::word(bytes, last)?;
        if table > last {
            return Err(malformed());
        }
        Ok(table)
    }
    fn word(bytes: &[u8], at: usize) -> io::Result<usize> {
        let word = bytes.get(at..at + 4).ok_or_else(malformed)?;
        Ok(u32::from_le_bytes(word.try_into().expect("four bytes")) as usize)
    }
    /// The end of the last chunk is the word after the starts.
    fn between(starts: &[u8], index: usize) -> io::Result<Range<usize>> {
        Ok(Self::word(starts, 4 * index)?..Self::word(starts, 4 * index + 4)?)
    }
    /// Read all chunks on disk that some terms are in, before the terms are used in
    /// any order. The terms are those of a bounded number of rows.
    pub async fn fetch(&self, terms: &[Id]) -> io::Result<Fetched> {
        let mut fetched = Fetched::default();
        if !self.is_spilled() {
            return Ok(fetched);
        }
        // bounded: the terms of the rows that the caller formats together.
        let mut chunks: Vec<u64> = terms
            .iter()
            .filter_map(|id| Some(id.ordinal().checked_sub(1)? / CHUNK_TERMS as u64))
            .collect();
        chunks.sort_unstable();
        chunks.dedup();
        let known = self.segments.chunks.load(Ordering::Acquire);
        let mut parts = Vec::new();
        let mut source = None;
        let (mut segment, mut end) = (None, 0);
        for number in chunks.into_iter().take_while(|number| *number < known) {
            if number >= end {
                let position = self.segments.of_chunk(number)?;
                let next = self.segments.get(position + 1);
                end = next.map_or(known, |next| next.first);
                segment = Some(self.segments.get(position)?);
            }
            if let Some(segment) = segment
                && let Place::File(file, offset, _, starts) = &segment.place
            {
                let range = Self::between(&starts.bytes, (number - segment.first) as usize)?;
                let length = range.len() as u32;
                fetched.chunks.push((number, fetched.length, length));
                fetched.length += length;
                parts.push((offset + range.start as u64, length));
                source = Some(file);
            }
        }
        if let Some(file) = source {
            fetched.bytes = Arc::new(Extent::Read(file.read_parts(parts).await?));
        }
        Ok(fetched)
    }
}

/// Chunks that were read together.
#[derive(Default)]
pub(super) struct Fetched {
    /// The number of each chunk, and its start and length in the bytes.
    chunks: Vec<(u64, u32, u32)>,
    length: u32,
    bytes: Arc<Extent>,
}
impl Fetched {
    fn get(&self, number: u64) -> Option<Encoded> {
        let at = self.chunks.binary_search_by_key(&number, |c| c.0).ok()?;
        let (_, start, length) = self.chunks[at];
        let start = start as usize;
        let range = start..start + length as usize;
        Some(Encoded::Extent(self.bytes.clone(), range))
    }
}

/// Reads texts, and keeps the last chunk: neighbours are often read together.
pub(super) struct TextReader {
    texts: Arc<Texts>,
    chunk: Option<(u64, Encoded, Pieces)>,
    text: Vec<u8>,
    fetched: Arc<Fetched>,
}
impl TextReader {
    pub fn new(texts: &Arc<Texts>) -> Self {
        Self {
            texts: texts.clone(),
            chunk: None,
            text: Vec::new(),
            fetched: Arc::default(),
        }
    }
    /// Use these chunks before any others.
    pub fn expect(&mut self, fetched: &Arc<Fetched>) {
        self.fetched = fetched.clone();
    }
    /// The bytes of the term with this ordinal.
    pub async fn bytes(&mut self, ordinal: u64) -> io::Result<&[u8]> {
        let at = ordinal.checked_sub(1).ok_or_else(malformed)?;
        let (number, index) = (at / CHUNK_TERMS as u64, at as usize % CHUNK_TERMS);
        // The last chunk can have got more texts since it was read.
        let known = self.chunk.take();
        let known = known.filter(|(known, _, pieces)| *known == number && index < pieces.count);
        let (_, encoded, pieces) = self.chunk.insert(match known {
            Some(known) => known,
            None => {
                let encoded = match self.fetched.get(number) {
                    Some(encoded) => encoded,
                    None => self.texts.load(number).await?,
                };
                let pieces = Pieces::read(encoded.bytes(&self.texts)?, encoded.texts())?;
                (number, encoded, pieces)
            }
        });
        pieces.text(encoded.bytes(&self.texts)?, index, &mut self.text)?;
        Ok(&self.text)
    }
    pub async fn ordinal(&mut self, ordinal: u64) -> io::Result<&str> {
        std::str::from_utf8(self.bytes(ordinal).await?).map_err(io::Error::other)
    }
    pub async fn get(&mut self, id: Id) -> io::Result<&str> {
        self.ordinal(id.ordinal()).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_of_a_chunk_read_back_one_by_one() {
        let texts = [
            "<http://a/b1>",
            "<http://a/b1/c>",
            "",
            "\"x\"",
            "<http://a/b2>",
            "<http://a/b1/c/d>",
            "\"x y\"",
            "<http://a/b2>",
            "<http://z>",
            "\"é\"",
            "\"ê\"",
        ];
        let (mut chunk, mut data, mut rests) = (Chunk::default(), Vec::new(), Vec::new());
        for text in texts {
            chunk.encode(text.as_bytes(), &mut data, &mut rests);
        }
        data.append(&mut rests);
        let pieces = Pieces::read(&data, texts.len()).unwrap();
        let mut out = Vec::new();
        for (index, text) in texts.iter().enumerate().rev() {
            pieces.text(&data, index, &mut out).unwrap();
            assert_eq!(out, text.as_bytes());
        }
        assert!(pieces.text(&data, texts.len(), &mut out).is_err());
        assert!(Pieces::read(&data[..data.len() - 1], texts.len()).is_err());
    }
}
