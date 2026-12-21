//! What all workers of a round share.
use super::{
    super::{
        Env,
        key::Order,
        run::{KeySession, Keys},
    },
    Bounds,
    join::{Join, Part},
    rule::Bindings,
};
use crate::{
    cli::id::Id,
    reasoning::{Inference, bulk::Review},
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::{Notify, mpsc};

pub(super) enum Work {
    /// Some of the driving rows of a join.
    Drive(Part),
    /// A part of one large probe, for bindings that all look for the same rows.
    Probe {
        join: usize,
        depth: usize,
        group: Arc<[Bindings]>,
        keys: Keys,
        order: Order,
        range: Bounds,
    },
}
#[derive(Default)]
struct Queue {
    // bounded: some parts for each worker, run and rule, and PROBES parts of probes
    // for each worker.
    work: VecDeque<Work>,
    /// Workers that can still add work.
    busy: usize,
}

/// What the caller keeps for itself.
pub(in crate::cli::store) struct Reservations {
    /// Rows that the rules must not read.
    // bounded: pairs of mapped datatypes of the finite catalogue.
    pub hidden: Arc<[[Id; 3]]>,
    /// Which derived rows it decides about.
    pub review: Option<Review<Id>>,
}

pub(super) struct Round {
    pub env: Arc<Env>,
    pub joins: Vec<Join>,
    rules: Reservations,
    pub reviewed: mpsc::Sender<Inference<Id>>,
    pub matches: AtomicU64,
    /// Empty; each worker sorts its rows by the same rules.
    pub session: KeySession,
    /// Rows that drive the round: more than this are not worth remembering.
    pub driving: u64,
    queue: Mutex<Queue>,
    changed: Notify,
}
impl Round {
    pub fn new(
        env: &Arc<Env>,
        joins: Vec<Join>,
        session: KeySession,
        reviewed: mpsc::Sender<Inference<Id>>,
        rules: Reservations,
    ) -> Self {
        let parts = joins.iter().enumerate();
        let parts = parts.flat_map(|(number, join)| join.parts(number, env));
        let mut driving = 0;
        let work = parts
            .inspect(|part| driving += part.keys.estimate(part.range))
            .map(Work::Drive)
            .collect();
        Self {
            env: env.clone(),
            rules,
            reviewed,
            matches: AtomicU64::new(0),
            session,
            driving,
            queue: Mutex::new(Queue { work, busy: 0 }),
            changed: Notify::new(),
            joins,
        }
    }
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn waiting(&self) -> usize {
        self.queue().work.len()
    }
    /// The next piece of work. `None` when no worker can add any more.
    pub async fn take(&self) -> Option<Work> {
        loop {
            let mut changed = std::pin::pin!(self.changed.notified());
            changed.as_mut().enable();
            {
                let mut queue = self.queue();
                if let Some(work) = queue.work.pop_front() {
                    queue.busy += 1;
                    return Some(work);
                }
                if queue.busy == 0 {
                    return None;
                }
            }
            changed.await;
        }
    }
    pub fn done(&self) {
        let mut queue = self.queue();
        queue.busy -= 1;
        if queue.busy == 0 && queue.work.is_empty() {
            self.changed.notify_waiters();
        }
    }
    /// Offer the parts of a large probe to other workers, unless they have enough to
    /// do. The caller then does it alone.
    pub fn share(&self, parts: impl ExactSizeIterator<Item = Work>) -> bool {
        /// Parts of probes that can wait for each worker.
        const PROBES: usize = 16;
        {
            let mut queue = self.queue();
            if queue.work.len() + parts.len() > PROBES * self.env.budget.workers() {
                return false;
            }
            queue.work.extend(parts);
        }
        self.changed.notify_waiters();
        true
    }
    pub fn count(&self, matches: u64) {
        self.matches.fetch_add(matches, Ordering::Relaxed);
    }
    pub fn hides(&self, row: &[Id; 3]) -> bool {
        !self.rules.hidden.is_empty() && self.rules.hidden.contains(row)
    }
    /// Whether the caller decides about a derived row.
    pub fn needs_review(&self, [s, p, o]: &[Id; 3]) -> bool {
        let Some(review) = &self.rules.review else {
            return false;
        };
        let class = |term: &Id| review.classes.iter().find(|(class, _)| class == term);
        if *p == review.subclass {
            return class(o).is_some() && class(s).is_some();
        }
        if *p != review.rdf_type {
            return false;
        }
        let Some((_, certain)) = class(o) else {
            return false;
        };
        match s.class().datatype() {
            Some(datatype) => review.map.contains(datatype) && !certain.contains(datatype),
            None => class(s).is_some(),
        }
    }
}
