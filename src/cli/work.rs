//! The aggregate work budget of one command.
use std::{
    io,
    sync::atomic::{AtomicU64, Ordering},
};

pub(super) struct Work {
    taken: AtomicU64,
    limit: u64,
}
impl Work {
    pub fn new(limit: u64) -> Self {
        Self {
            taken: AtomicU64::new(0),
            limit,
        }
    }
    pub fn step(&self) -> io::Result<()> {
        self.steps(1)
    }
    pub fn steps(&self, count: u64) -> io::Result<()> {
        self.taken
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                n.checked_add(count).filter(|n| *n <= self.limit)
            })
            .map(|_| ())
            .map_err(|_| io::Error::other("aggregate work step limit exceeded"))
    }
}
