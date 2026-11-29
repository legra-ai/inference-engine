use inference_engine::reasoning::{TripleCursor, TripleSource};
use std::{
    io,
    sync::atomic::{AtomicUsize, Ordering},
};
pub struct SecondScanFailure<S> {
    inner: S,
    scans: AtomicUsize,
}
impl<S> SecondScanFailure<S> {
    pub fn new(inner: S) -> Self {
        Self {
            inner,
            scans: AtomicUsize::new(0),
        }
    }
}
pub struct Cursor<C> {
    inner: C,
    fail_eof: bool,
}
impl<S: TripleSource<Term = u64, Error = io::Error>> TripleSource for SecondScanFailure<S> {
    type Term = u64;
    type Error = io::Error;
    type Cursor = Cursor<S::Cursor>;
    async fn scan(&self, pattern: [Option<u64>; 3]) -> io::Result<Self::Cursor> {
        let fail_eof = self.scans.fetch_add(1, Ordering::SeqCst) == 1;
        Ok(Cursor {
            inner: self.inner.scan(pattern).await?,
            fail_eof,
        })
    }
}
impl<C: TripleCursor<Term = u64, Error = io::Error>> TripleCursor for Cursor<C> {
    type Term = u64;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[u64; 3]>> {
        let row = self.inner.next().await?;
        if row.is_none() && self.fail_eof {
            return Err(io::Error::other("projection EOF failed"));
        }
        Ok(row)
    }
}
