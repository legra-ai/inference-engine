//! The texts of all terms, by identifier.
//!
//! Terms are numbered in the order in which they first occur, and neighbours in
//! that order usually look alike. Each text is stored as the length of the prefix
//! that it shares with one of the three texts before it, and the rest. A chunk of
//! 16 texts can be read without any other, and chunks are grouped in segments that
//! go to disk as a whole when memory is short.
mod chunk;
mod reader;
mod segments;
use super::{
    Env,
    disk::ScratchFile,
    storage::{Held, Place},
};
use chunk::{CHUNK_TERMS, Chunk};
pub(super) use reader::TextReader;
use segments::{Segment, Segments};
use std::{
    io,
    sync::{
        Arc, Mutex, PoisonError, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

const SEGMENT_BYTES: usize = 32 * 1024;

fn malformed() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "malformed scratch dictionary")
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

/// A segment, and its bytes once a second chunk of it was wanted.
type Cached = Option<(u64, Option<Arc<Vec<u8>>>)>;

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
            let segment = self.place(first, bytes).await?;
            let mut open = self.open.write().unwrap_or_else(PoisonError::into_inner);
            self.segments.push(segment, first + chunks as u64);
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
    /// Put a segment away.
    async fn place(&self, first: u64, bytes: Vec<u8>) -> io::Result<Segment> {
        let starts = bytes[Segment::table(&bytes)?..].to_vec();
        let open = async || self.file().await;
        let place = self.env.put(bytes, open).await?;
        let starts = match place {
            Place::Memory(_) => None,
            Place::File(..) => {
                self.spilled.store(true, Ordering::Relaxed);
                Some(Held::new(&self.env, starts))
            }
        };
        Ok(Segment {
            first,
            place,
            starts,
        })
    }
    async fn file(&self) -> io::Result<Arc<ScratchFile>> {
        let mut file = self.file.lock().await;
        if let Some(file) = &*file {
            return Ok(file.clone());
        }
        Ok(file.insert(self.env.disk.create().await?).clone())
    }
}
