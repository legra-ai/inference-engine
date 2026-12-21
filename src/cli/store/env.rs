use super::{budget::Budget, disk::Disk};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

/// The resources that every part of the store shares.
pub(in crate::cli) struct Env {
    pub budget: Budget,
    pub disk: Arc<Disk>,
    pub times: Times,
}

/// Elapsed time of the phases that use every worker, in microseconds. For the
/// measurements of the prototype.
#[derive(Default)]
pub(in crate::cli) struct Times {
    pub load: AtomicU64,
    pub emit: AtomicU64,
    pub derive: AtomicU64,
}
impl Times {
    pub fn add(counter: &AtomicU64, since: Instant) {
        counter.fetch_add(since.elapsed().as_micros() as u64, Ordering::Relaxed);
    }
    pub fn seconds(counter: &AtomicU64) -> f64 {
        counter.load(Ordering::Relaxed) as f64 / 1e6
    }
}
