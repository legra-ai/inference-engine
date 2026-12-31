//! The aggregate work budget of one run.
use super::Limit;
use crate::cooperative;
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

pub(crate) struct Work {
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
            .map_err(|_| Limit::Steps.into())
    }
}

/// Counts the rows of one task for the run, and lets the runtime do something else now and then.
/// So a run ends at its limit, and when its caller leaves, also in the middle of a long round.
pub(crate) struct Pace {
    /// `None` if the steps do not count.
    work: Option<Arc<Work>>,
    /// The steps of the task, and those of them that the run knows.
    counted: u64,
    known: u64,
    /// How much was done since the last pause, in rows.
    done: u64,
}
impl Pace {
    /// Rows between two pauses. They take less than a millisecond.
    pub const ROWS: u64 = 16 * 1024;

    pub const fn new(work: Option<Arc<Work>>) -> Self {
        Self {
            work,
            counted: 0,
            known: 0,
            done: 0,
        }
    }
    /// Count a block of rows that the task looks at next.
    #[inline]
    pub async fn rows(&mut self, count: u64) -> io::Result<()> {
        self.counted += count;
        self.passed(count).await
    }
    /// The task does something that takes as long as this many rows, and is no step.
    #[inline]
    pub async fn passed(&mut self, rows: u64) -> io::Result<()> {
        self.done += rows;
        if self.done < Self::ROWS {
            return Ok(());
        }
        self.done = 0;
        self.settle()?;
        cooperative::pause().await;
        Ok(())
    }
    /// Give the run the steps that it does not know yet.
    fn settle(&mut self) -> io::Result<()> {
        let steps = self.counted - self.known;
        self.known = self.counted;
        self.work.as_ref().map_or(Ok(()), |work| work.steps(steps))
    }
    /// All steps of the task, which is done.
    pub fn end(mut self) -> io::Result<u64> {
        self.settle()?;
        Ok(self.counted)
    }
}
