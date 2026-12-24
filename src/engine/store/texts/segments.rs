//! The complete segments of texts.
use super::{
    super::storage::{Held, Place},
    malformed,
};
use std::{
    io,
    ops::Range,
    sync::{
        OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

/// The complete segments. Entries are only added, so reading needs no lock.
pub(super) struct Segments {
    /// Part `n` has room for 64 << n segments.
    parts: [OnceLock<Box<[OnceLock<Segment>]>>; 26],
    count: AtomicUsize,
    /// Chunks in them: any chunk below is found without the open segment.
    chunks: AtomicU64,
}
impl Segments {
    const FIRST: usize = 64;
    pub fn new() -> Self {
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
    pub fn get(&self, index: usize) -> io::Result<&Segment> {
        let (part, at) = Self::place(index);
        let segment = self.parts[part].get().and_then(|part| part.get(at)?.get());
        segment.ok_or_else(malformed)
    }
    /// Add the next segment. One caller at a time.
    pub fn push(&self, segment: Segment, chunks: u64) {
        let index = self.count.load(Ordering::Relaxed);
        let (part, at) = Self::place(index);
        let room = || (0..Self::FIRST << part).map(|_| OnceLock::new()).collect();
        // The slot is free: segments are added in order, by one caller.
        let _ = self.parts[part].get_or_init(room)[at].set(segment);
        self.count.store(index + 1, Ordering::Release);
        self.chunks.store(chunks, Ordering::Release);
    }
    /// The number of chunks in complete segments.
    pub fn chunks(&self) -> u64 {
        self.chunks.load(Ordering::Acquire)
    }
    /// The segment with a chunk, which must be below `chunks`.
    pub fn of_chunk(&self, number: u64) -> io::Result<usize> {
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
pub(super) struct Segment {
    /// Number of the first chunk.
    pub first: u64,
    pub place: Place,
    /// The chunk starts of a segment on disk stay in memory: one chunk can then be
    /// read without the others.
    pub starts: Option<Held>,
}
impl Segment {
    /// Where a chunk of a segment is.
    pub fn chunk(bytes: &[u8], index: usize) -> io::Result<Range<usize>> {
        Self::between(&bytes[Self::table(bytes)?..], index)
    }
    /// Where the chunk starts of a segment begin.
    pub fn table(bytes: &[u8]) -> io::Result<usize> {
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
    pub fn between(starts: &[u8], index: usize) -> io::Result<Range<usize>> {
        Ok(Self::word(starts, 4 * index)?..Self::word(starts, 4 * index + 4)?)
    }
    /// Where a chunk of a segment on disk is.
    pub fn on_disk(&self, index: usize) -> io::Result<Range<usize>> {
        let starts = self.starts.as_ref().ok_or_else(malformed)?;
        Self::between(&starts.bytes, index)
    }
}
