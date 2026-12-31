//! Keeps the encoded rows of sorted runs in memory, and on disk when that is short.
use super::{
    budget::Budget,
    disk::{Disk, ScratchFile},
    tuples::TupleNames,
};
use crate::{cooperative, engine::work::Work};
use sort_governor::{ColumnSegment, ColumnSession, ColumnStorage, ColumnWriter, SorterError};
use std::{fmt, io, sync::Arc};
use tokio::sync::{Mutex, MutexGuard};

/// The resources that every part of the store shares.
pub(super) struct Env {
    pub budget: Budget,
    pub disk: Arc<Disk>,
    /// The steps of the run.
    pub work: Arc<Work>,
    /// Names rows of the relations that only a program knows.
    pub tuples: TupleNames,
    /// Whoever has it can sort with every worker during a round.
    all_workers: Mutex<()>,
    /// How often shapes were checked for some of their nodes.
    #[cfg(test)]
    pub checks: std::sync::atomic::AtomicUsize,
    /// How often a class was looked up for a condition or for the rules.
    #[cfg(test)]
    pub class_lookups: std::sync::atomic::AtomicUsize,
}
impl Env {
    pub fn new(budget: Budget, disk: Disk, max_steps: u64) -> Self {
        Self {
            budget,
            disk: Arc::new(disk),
            work: Arc::new(Work::new(max_steps)),
            tuples: TupleNames::new(),
            all_workers: Mutex::default(),
            #[cfg(test)]
            checks: Default::default(),
            #[cfg(test)]
            class_lookups: Default::default(),
        }
    }
    /// Sort about `count` distinct rows on one of the workers, while others may sort
    /// too. Many rows are sorted by all, and wait for their turn. It lasts as long as
    /// the second value.
    pub async fn sort_in_turn<R: sort_governor::ColumnRow<N>, const N: usize>(
        self: &Arc<Self>,
        count: u64,
    ) -> (ColumnSession<R, N, Self>, Option<MutexGuard<'_, ()>>) {
        if count > self.budget.sorted_rows() as u64 {
            let turn = self.all_workers.lock().await;
            return (self.sort(), Some(turn));
        }
        let session = ColumnSession::with_storage(self.budget.plan(), self.clone());
        (session.distinct(), None)
    }
    /// Sort distinct rows that arrive on one task, with every worker.
    pub fn sort<R: sort_governor::ColumnRow<N>, const N: usize>(
        self: &Arc<Self>,
    ) -> ColumnSession<R, N, Self> {
        ColumnSession::with_storage(self.budget.plan_for_all(), self.clone())
            .distinct()
            .with_workers(self.budget.workers())
    }
    /// Sort distinct rows that come now and then.
    pub fn sort_few<R: sort_governor::ColumnRow<N>, const N: usize>(
        self: &Arc<Self>,
    ) -> ColumnSession<R, N, Self> {
        ColumnSession::with_storage(self.budget.small_plan(), self.clone()).distinct()
    }
    /// Sort rows that come now and then, and keep equal ones.
    pub fn sort_all<R: sort_governor::ColumnRow<N>, const N: usize>(
        self: &Arc<Self>,
    ) -> ColumnSession<R, N, Self> {
        ColumnSession::with_storage(self.budget.small_plan(), self.clone())
    }
    /// Keep bytes in memory if there is room, or if there is no other place.
    fn keep(self: &Arc<Self>, bytes: Vec<u8>) -> Result<io::Result<Held>, Vec<u8>> {
        let count = bytes.len() as u64;
        if !self.budget.has_room(count) {
            if self.disk.is_usable() {
                return Err(bytes);
            }
            if let Err(error) = self.budget.emergency(count) {
                return Ok(Err(error));
            }
        }
        Ok(Ok(Held::new(self, bytes)))
    }
    /// Keep bytes: in memory while there is room, else in the file that `open` names.
    pub async fn put(
        self: &Arc<Self>,
        bytes: Vec<u8>,
        open: impl AsyncFnOnce() -> io::Result<Arc<ScratchFile>>,
    ) -> io::Result<Place> {
        let bytes: Arc<[u8]> = match self.keep(bytes) {
            Ok(held) => return held.map(Place::Memory),
            Err(bytes) => bytes.into(),
        };
        let length = bytes.len();
        let written = async {
            let file = open().await?;
            let offset = file.append(bytes.clone()).await?;
            Ok(Place::File(file, offset, length))
        };
        match written.await {
            // Go on in memory for as long as that is possible.
            Err(error) if Self::is_full(&error) => {
                self.disk.fill();
                self.budget.emergency(length as u64)?;
                Ok(Place::Memory(Held::new(self, bytes.to_vec())))
            }
            written => written,
        }
    }
    fn is_full(error: &io::Error) -> bool {
        matches!(
            error.kind(),
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
        )
    }
}

/// Memory that counts against the budget for as long as it lives.
pub(super) struct Held {
    pub bytes: Box<[u8]>,
    env: Arc<Env>,
}
impl Held {
    pub fn new(env: &Arc<Env>, bytes: Vec<u8>) -> Self {
        env.budget.hold(bytes.len() as u64);
        Self {
            bytes: bytes.into(),
            env: env.clone(),
        }
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        self.env.budget.release(self.bytes.len() as u64);
    }
}
/// Where some bytes are.
pub(super) enum Place {
    Memory(Held),
    /// Offset and length in a file.
    File(Arc<ScratchFile>, u64, usize),
}

/// A failure of the store below a sort, as the input or output error that it is.
#[derive(Debug)]
pub(super) struct StoreError(io::Error);
impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.0.source()
    }
}
impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        Self(error)
    }
}
impl From<SorterError> for StoreError {
    fn from(error: SorterError) -> Self {
        Self(io::Error::other(error))
    }
}
impl From<StoreError> for io::Error {
    fn from(StoreError(error): StoreError) -> Self {
        error
    }
}

impl ColumnStorage for Env {
    type Error = StoreError;
    type Writer = RunWriter;
    type Segment = Place;
    /// The plans of the budget bound the buffers.
    type Charge = ();
    fn writer(self: &Arc<Self>) -> RunWriter {
        RunWriter {
            env: self.clone(),
            file: None,
        }
    }
    fn charge(self: &Arc<Self>, _bytes: usize) -> Result<(), StoreError> {
        Ok(())
    }
    fn segment_bytes(&self) -> usize {
        self.budget.segment_bytes()
    }
    fn read_bytes(&self) -> usize {
        self.budget.read_bytes()
    }
    fn cursors(&self, bytes: usize) -> usize {
        self.budget.cursors(bytes)
    }
}

/// Puts the segments of one run in one file, when they do not stay in memory.
pub(super) struct RunWriter {
    env: Arc<Env>,
    file: Option<Arc<ScratchFile>>,
}
impl ColumnWriter for RunWriter {
    type Segment = Place;
    type Error = StoreError;
    async fn write(&mut self, bytes: Vec<u8>) -> Result<Place, StoreError> {
        // A run whose first write is short has no other one.
        let large = bytes.len() >= self.env.budget.segment_bytes();
        let known = &mut self.file;
        let disk = &self.env.disk;
        let open = async || match known {
            Some(file) => Ok(file.clone()),
            None => Ok(known.insert(disk.file_for_run(large).await?).clone()),
        };
        let place = self.env.put(bytes, open).await?;
        // A long merge has no other place where it can end early.
        cooperative::pause().await;
        Ok(place)
    }
}
impl ColumnSegment for Place {
    type Bytes = Vec<u8>;
    type Error = StoreError;
    fn memory(&self) -> Option<&[u8]> {
        match self {
            Self::Memory(held) => Some(&held.bytes),
            Self::File(..) => None,
        }
    }
    async fn read(&self, at: usize, length: usize) -> Result<Vec<u8>, StoreError> {
        match self {
            Self::Memory(held) => {
                let bytes = held.bytes.get(at..at + length);
                Ok(bytes
                    .ok_or(io::Error::from(io::ErrorKind::UnexpectedEof))?
                    .to_vec())
            }
            Self::File(file, offset, _) => Ok(file.read(offset + at as u64, length).await?),
        }
    }
}
