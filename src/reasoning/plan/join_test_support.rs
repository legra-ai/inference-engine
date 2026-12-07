use super::{Pattern, Slot};
use crate::reasoning::{Inference, ReasoningStore, TripleCursor, TripleSource};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) struct Control(pub Arc<AtomicBool>);
impl Control {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }
}
impl ReasoningStore for Control {
    type Term = u64;
    type Error = io::Error;
    type Snapshot = Rows<0>;
    async fn resolve_iri(&mut self, _: &str) -> io::Result<u64> {
        panic!("join must use compiled keys");
    }
    async fn snapshot(&mut self) -> io::Result<Rows<0>> {
        panic!("join must use its selected immutable source");
    }
    async fn contains(&mut self, _: &[u64; 3]) -> io::Result<bool> {
        panic!("join must not read outside its selected source");
    }
    async fn insert_inferred(&mut self, _: Inference<u64>) -> io::Result<bool> {
        panic!("join must not publish results");
    }
    fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

pub(super) struct Rows<const N: usize>(pub [[u64; 3]; N]);
pub(super) struct Cursor<const N: usize> {
    rows: std::array::IntoIter<[u64; 3], N>,
    pattern: [Option<u64>; 3],
}
impl<const N: usize> TripleSource for Rows<N> {
    type Term = u64;
    type Error = io::Error;
    type Cursor = Cursor<N>;
    async fn scan(&self, pattern: [Option<u64>; 3]) -> io::Result<Cursor<N>> {
        assert!(N <= 16); // bounded: at most sixteen literal synthetic rows per fixture.
        Ok(Cursor {
            rows: self.0.into_iter(),
            pattern,
        })
    }
}
impl<const N: usize> TripleCursor for Cursor<N> {
    type Term = u64;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[u64; 3]>> {
        Ok(self.rows.find(|row| {
            self.pattern
                .iter()
                .zip(row)
                .all(|(bound, key)| bound.is_none_or(|b| b == *key))
        }))
    }
}
pub(super) fn chain() -> [Pattern<u64>; 4] {
    std::array::from_fn(|i| {
        Pattern([
            Slot::Variable(i),
            Slot::Constant(10 + i as u64),
            Slot::Variable(i + 1),
        ])
    })
}
