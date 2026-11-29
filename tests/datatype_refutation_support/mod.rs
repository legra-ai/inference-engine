use inference_engine::{
    entailment::{EntailmentTerms, IriTermAccess},
    reasoning::{TripleCursor, TripleSource},
};
use std::{
    io,
    num::NonZeroU32,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

pub struct Cancellable<'a, A> {
    pub inner: &'a A,
    pub cancelled: Arc<AtomicBool>,
}
impl<A: EntailmentTerms<Term = u64, Error = io::Error>> EntailmentTerms for Cancellable<'_, A> {
    type Term = u64;
    type Error = io::Error;
    async fn is_blank(&self, term: &u64) -> io::Result<bool> {
        self.inner.is_blank(term).await
    }
    async fn triple_term(&self, term: &u64) -> io::Result<Option<[u64; 3]>> {
        self.inner.triple_term(term).await
    }
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst) || self.inner.is_cancelled()
    }
}
impl<A: IriTermAccess<Term = u64, Error = io::Error>> IriTermAccess for Cancellable<'_, A> {
    type Iri<'a>
        = A::Iri<'a>
    where
        Self: 'a;
    async fn iri<'a>(
        &'a self,
        term: &'a u64,
        maximum: NonZeroU32,
    ) -> io::Result<Option<Self::Iri<'a>>> {
        self.inner.iri(term, maximum).await
    }
}
pub struct CancelAtEof<S> {
    inner: S,
    cancelled: Arc<AtomicBool>,
    scan_to_cancel: usize,
    scans: AtomicUsize,
}
impl<S> CancelAtEof<S> {
    pub fn new(inner: S, cancelled: Arc<AtomicBool>, scan_to_cancel: usize) -> Self {
        Self {
            inner,
            cancelled,
            scan_to_cancel,
            scans: AtomicUsize::new(0),
        }
    }
}
pub struct Cursor<C> {
    inner: C,
    cancelled: Arc<AtomicBool>,
    cancel_at_eof: bool,
}
impl<S: TripleSource<Term = u64, Error = io::Error>> TripleSource for CancelAtEof<S> {
    type Term = u64;
    type Error = io::Error;
    type Cursor = Cursor<S::Cursor>;
    async fn scan(&self, pattern: [Option<u64>; 3]) -> io::Result<Self::Cursor> {
        Ok(Cursor {
            inner: self.inner.scan(pattern).await?,
            cancelled: self.cancelled.clone(),
            cancel_at_eof: self.scans.fetch_add(1, Ordering::SeqCst) == self.scan_to_cancel,
        })
    }
}
impl<C: TripleCursor<Term = u64, Error = io::Error>> TripleCursor for Cursor<C> {
    type Term = u64;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[u64; 3]>> {
        let row = self.inner.next().await?;
        if row.is_none() && self.cancel_at_eof {
            self.cancelled.store(true, Ordering::SeqCst);
        }
        Ok(row)
    }
}
