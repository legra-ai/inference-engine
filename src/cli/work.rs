//! The aggregate work budget of one command.
use std::{
    io,
    sync::atomic::{AtomicU64, Ordering},
};

pub(super) struct Work {
    steps: AtomicU64,
    limit: u64,
}
impl Work {
    pub fn new(limit: u64) -> Self {
        Self {
            steps: AtomicU64::new(0),
            limit,
        }
    }
    pub fn step(&self) -> io::Result<()> {
        self.steps
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < self.limit).then(|| n + 1)
            })
            .map(|_| ())
            .map_err(|_| io::Error::other("aggregate work step limit exceeded"))
    }
}
