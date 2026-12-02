use crate::source_support;
use inference_engine::reasoning::{Inference, ReasoningStore, TripleCursor, TripleSource};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

pub struct Graph<S> {
    pub inner: S,
    pub scans: AtomicUsize,
    pub trigger_scan: usize,
    pub fail: bool,
    pub cancel: Option<Arc<AtomicBool>>,
}
impl<S> Graph<S> {
    pub fn new(inner: S, trigger_scan: usize, fail: bool, cancel: Option<Arc<AtomicBool>>) -> Self {
        Self {
            inner,
            scans: AtomicUsize::new(0),
            trigger_scan,
            fail,
            cancel,
        }
    }
}
pub struct Cursor<C> {
    inner: C,
    fail: bool,
    cancel: Option<Arc<AtomicBool>>,
}
impl<S: TripleSource<Term = u64, Error = io::Error>> TripleSource for Graph<S> {
    type Term = u64;
    type Error = io::Error;
    type Cursor = Cursor<S::Cursor>;
    async fn scan(&self, pattern: [Option<u64>; 3]) -> io::Result<Self::Cursor> {
        let trigger = self.scans.fetch_add(1, Ordering::Relaxed) + 1 == self.trigger_scan;
        Ok(Cursor {
            inner: self.inner.scan(pattern).await?,
            fail: trigger && self.fail,
            cancel: trigger.then(|| self.cancel.clone()).flatten(),
        })
    }
}
impl<C: TripleCursor<Term = u64, Error = io::Error>> TripleCursor for Cursor<C> {
    type Term = u64;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[u64; 3]>> {
        let row = self.inner.next().await?;
        if row.is_none() {
            if let Some(flag) = &self.cancel {
                flag.store(true, Ordering::Relaxed);
            }
            if self.fail {
                return Err(io::Error::other("injected late EOF failure"));
            }
        }
        Ok(row)
    }
}

pub struct Store {
    pub inner: source_support::Store,
    pub backend_cancel: Arc<AtomicBool>,
    pub cancel_after_write: Option<Arc<AtomicBool>>,
    pub fail_snapshot: Option<usize>,
    snapshots: usize,
}
impl Store {
    pub fn new(inner: source_support::Store) -> Self {
        Self {
            inner,
            backend_cancel: Arc::new(AtomicBool::new(false)),
            cancel_after_write: None,
            fail_snapshot: None,
            snapshots: 0,
        }
    }
}
impl ReasoningStore for Store {
    type Term = u64;
    type Error = io::Error;
    type Snapshot = <source_support::Store as ReasoningStore>::Snapshot;
    async fn resolve_iri(&mut self, iri: &str) -> io::Result<u64> {
        self.inner.resolve_iri(iri).await
    }
    async fn snapshot(&mut self) -> io::Result<Self::Snapshot> {
        self.snapshots += 1;
        if self.fail_snapshot == Some(self.snapshots) {
            return Err(io::Error::other("injected closure snapshot failure"));
        }
        self.inner.snapshot().await
    }
    async fn contains(&mut self, row: &[u64; 3]) -> io::Result<bool> {
        self.inner.contains(row).await
    }
    async fn insert_inferred(&mut self, inference: Inference<u64>) -> io::Result<bool> {
        let inserted = self.inner.insert_inferred(inference).await?;
        if inserted && let Some(flag) = &self.cancel_after_write {
            flag.store(true, Ordering::Relaxed);
        }
        Ok(inserted)
    }
    // This backend deliberately has its own cancellation domain, separate from Access.
    fn is_cancelled(&self) -> bool {
        self.backend_cancel.load(Ordering::Relaxed)
    }
}
