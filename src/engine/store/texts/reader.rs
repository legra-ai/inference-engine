//! Reading texts back.
use super::{CHUNK_TERMS, Texts, chunk::Pieces, malformed, segments::Segment};
use crate::engine::{id::Id, store::storage::Place};
use std::{
    io,
    ops::Range,
    sync::{Arc, PoisonError},
};

/// The bytes of one encoded chunk.
enum Encoded {
    /// In a segment in memory, by its number.
    Segment(usize, Range<usize>),
    Extent(Arc<Vec<u8>>, Range<usize>),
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
impl Texts {
    async fn load(&self, number: u64) -> io::Result<Encoded> {
        if number >= self.segments.chunks() {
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
        let (file, offset, bytes) = match &segment.place {
            Place::Memory(held) => {
                let range = Segment::chunk(&held.bytes, index)?;
                return Ok(Encoded::Segment(position, range));
            }
            Place::File(file, offset, bytes) => (file, *offset, *bytes),
        };
        let slot = &self.cache[position % self.cache.len()];
        let cached = slot.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let extent = match cached {
            Some((known, Some(extent))) if known == segment.first => extent,
            Some((known, None)) if known == segment.first => {
                let extent = Arc::new(file.read(offset, bytes).await?);
                *slot.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some((segment.first, Some(extent.clone())));
                extent
            }
            // Terms in no special order: read no more than the chunk.
            _ => {
                *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some((segment.first, None));
                let range = segment.on_disk(index)?;
                let length = range.len();
                let extent = file.read(offset + range.start as u64, length).await?;
                return Ok(Encoded::Extent(Arc::new(extent), 0..length));
            }
        };
        let range = Segment::chunk(&extent, index)?;
        Ok(Encoded::Extent(extent, range))
    }
    /// Read all chunks on disk that some terms are in, before the terms are used in
    /// any order. Those beyond `Budget::text_bytes` are left out, and are read one by
    /// one when they are used.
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
        let known = self.segments.chunks();
        let most = self.env.budget.text_bytes();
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
                && let Place::File(file, offset, _) = &segment.place
            {
                let range = segment.on_disk((number - segment.first) as usize)?;
                if fetched.length as usize + range.len() > most {
                    break;
                }
                let length = range.len() as u32;
                fetched.chunks.push((number, fetched.length, length));
                fetched.length += length;
                parts.push((offset + range.start as u64, length));
                source = Some(file);
            }
        }
        if let Some(file) = source {
            fetched.bytes = Arc::new(file.read_parts(parts).await?);
        }
        Ok(fetched)
    }
}

/// Chunks that were read together.
#[derive(Default)]
pub(in crate::engine::store) struct Fetched {
    /// The number of each chunk, and its start and length in the bytes.
    chunks: Vec<(u64, u32, u32)>,
    length: u32,
    bytes: Arc<Vec<u8>>,
}
impl Fetched {
    #[cfg(test)]
    pub fn bytes(&self) -> usize {
        self.bytes.len()
    }
    fn get(&self, number: u64) -> Option<Encoded> {
        let at = self.chunks.binary_search_by_key(&number, |c| c.0).ok()?;
        let (_, start, length) = self.chunks[at];
        let start = start as usize;
        let range = start..start + length as usize;
        Some(Encoded::Extent(self.bytes.clone(), range))
    }
}

/// Reads texts, and keeps the last chunk: neighbours are often read together.
pub(in crate::engine::store) struct TextReader {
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
    /// Read the chunks of some terms together, before the terms are used. Those read so
    /// before make room first.
    pub async fn fetch(&mut self, terms: impl Iterator<Item = Id>) -> io::Result<()> {
        self.fetched = Arc::default();
        if self.texts.is_spilled() {
            // bounded: `Budget::texts` terms.
            let terms: Vec<_> = terms.collect();
            self.fetched = Arc::new(self.texts.fetch(&terms).await?);
        }
        Ok(())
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
