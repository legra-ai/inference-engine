//! What all workers of a round share.
use super::{
    super::{
        Env,
        equality::{DraftedRow, WrittenTo},
        key::Order,
        named::Named,
        relation::View,
        run::{KeySession, Keys},
    },
    Bounds,
    calculate::Calculating,
    gathered::Sorting,
    join::{Join, Part},
    table::Table,
};
use crate::{
    engine::{id::Id, work::Work as Steps},
    reasoning::{Inference, bulk::Review, program::Rule},
};
use std::{
    collections::VecDeque,
    io,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::{Notify, mpsc};

pub(super) enum Work {
    /// Some of the driving rows of a join.
    Drive(Part),
    /// The one match of a rule without premises.
    Conclude(usize),
    /// A part of one large probe, for partial matches that all look for the same rows.
    Probe {
        join: usize,
        depth: usize,
        group: Arc<Table>,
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

/// What the rules of a round read.
pub(in crate::engine::store) struct Reading<'a> {
    pub rules: &'a [Rule<Id>],
    pub view: &'a View,
    pub earlier: Option<&'a View>,
    /// The rows of the graph now. Another round can have read the same view.
    // bounded: the runs of a relation.
    pub known: Vec<Keys>,
    /// The rows of the relations of the program.
    // bounded: as `known`.
    pub own: Vec<Keys>,
    /// The rows beside the facts, of which some say where paths lead.
    // bounded: as `known`.
    pub beside: Vec<Keys>,
    /// For rules that calculate something.
    pub calculating: Option<Calculating>,
    /// Gets to know which literals of the rules they write.
    pub asked: Option<(&'a Named, WrittenTo)>,
}
impl<'a> Reading<'a> {
    /// All of a graph that has not changed since the view, by rules without `NOT`.
    pub fn of(rules: &'a [Rule<Id>], view: &'a View, earlier: Option<&'a View>) -> Self {
        let runs = view.runs();
        Self {
            rules,
            view,
            earlier,
            known: runs.iter().map(|run| run.keys.clone()).collect(),
            own: Vec::new(),
            beside: Vec::new(),
            calculating: None,
            asked: None,
        }
    }
}

/// What the caller keeps for itself.
pub(in crate::engine::store) struct Reservations {
    /// Rows that the rules must not read.
    // bounded: pairs of mapped datatypes of the finite catalogue.
    pub hidden: Arc<[[Id; 3]]>,
    /// Which derived rows it decides about.
    pub review: Option<Review<Id>>,
    /// Whether the caller gets each match with its premises, and no row is derived.
    pub reports: bool,
    /// Whether the rows that are examined are steps of the run.
    pub counts: bool,
}

pub(super) struct Round {
    pub env: Arc<Env>,
    pub joins: Vec<Join>,
    rules: Reservations,
    pub reviewed: mpsc::Sender<Inference<Id>>,
    pub matches: AtomicU64,
    /// What counts the rows for the run. `None` for a search beside the reasoning.
    pub steps: Option<Arc<Steps>>,
    /// Empty; each worker sorts its rows by the same rules.
    pub session: KeySession,
    /// The same for what a round has beside facts, if a rule has any.
    pub aside: Option<Sorting>,
    pub calculating: Option<Calculating>,
    /// Rows that drive the round: more than this are not worth remembering.
    pub driving: u64,
    queue: Mutex<Queue>,
    changed: Notify,
}
impl Round {
    pub fn new(
        env: &Arc<Env>,
        joins: Vec<Join>,
        (session, aside): (KeySession, Option<Sorting>),
        reviewed: mpsc::Sender<Inference<Id>>,
        rules: Reservations,
        calculating: Option<Calculating>,
    ) -> Self {
        let parts = joins.iter().enumerate();
        let parts = parts.flat_map(|(number, join)| join.parts(number, env));
        let mut driving = 0;
        let alone = joins.iter().enumerate();
        let alone = alone.filter(|(_, join)| join.steps.is_empty());
        let work = parts
            .inspect(|part| driving += part.keys.estimate(part.range))
            .map(Work::Drive)
            .chain(alone.map(|(number, _)| Work::Conclude(number)))
            .collect();
        Self {
            env: env.clone(),
            steps: rules.counts.then(|| env.work.clone()),
            rules,
            calculating,
            reviewed,
            matches: AtomicU64::new(0),
            session,
            aside,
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
    /// Hand on what rules said about the literals that they wrote.
    pub async fn keep_told(&self, told: &mut Vec<DraftedRow>) -> io::Result<()> {
        // All of them write to the same draft.
        let mut written = self.joins.iter().filter_map(|join| join.written.as_ref());
        match written.next() {
            Some(written) if !told.is_empty() => written.keep(told).await,
            _ => Ok(()),
        }
    }
    pub fn count(&self, matches: u64) {
        self.matches.fetch_add(matches, Ordering::Relaxed);
    }
    pub fn hides(&self, row: &[Id; 3]) -> bool {
        !self.rules.hidden.is_empty() && self.rules.hidden.contains(row)
    }
    /// Whether the caller decides about a derived row.
    pub fn needs_review(&self, row: &[Id; 3]) -> bool {
        let review = self.rules.review.as_ref();
        self.rules.reports || review.is_some_and(|review| review.has(row))
    }
}
