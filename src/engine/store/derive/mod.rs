//! Applies compiled rules to whole runs, on every worker.
//!
//! Work is split by the rows that drive a join. The rows that a premise binds are
//! collected, sorted by what the next premise looks for, and looked up in one pass
//! over each run. Each worker sorts what it derives and drops duplicates; one merge
//! then combines the workers' rows without the known ones. The result is a set, so it
//! does not depend on which worker did what.
mod ahead;
mod calculate;
#[cfg(test)]
mod cyclic;
mod filters;
mod gathered;
mod groups;
mod join;
mod lookup;
mod presence;
mod restated;
mod round;
mod rule;
mod seen;
mod table;
#[cfg(test)]
mod tests;
mod triangle;
mod worker;
use super::{
    Env,
    equality::Written,
    key::Key,
    run::{KeySession, Keys},
};
use crate::{
    engine::id::Id,
    reasoning::{Evidence, Inference, Premises, program::Rule},
};
pub(super) use calculate::{Calculating, Calculator};
pub(super) use gathered::{Aside, UsedRow};
use gathered::{Gathered, Sorting};
pub(super) use groups::{Folding, GroupedRows, GroupingRule};
use join::Join;
use presence::Runs;
use round::Round;
pub(super) use round::{Reading, Reservations};
use sort_governor::ColumnSession;
use std::{
    io,
    ops::Bound,
    sync::{Arc, atomic::Ordering},
};
use tokio::{sync::mpsc, task::JoinSet};
use worker::Worker;

#[cfg(test)]
pub(super) use tests::{chain, env as environment};

pub(super) type Bounds = (Bound<Key>, Bound<Key>);

/// A round in progress. Dropping it stops the workers.
pub(crate) struct Derivation {
    round: Arc<Round>,
    reviewed: mpsc::Receiver<Inference<Id>>,
    workers: JoinSet<io::Result<(KeySession, Option<Sorting>)>>,
    derived: KeySession,
    aside: Option<Sorting>,
    /// The rules that put their matches in groups.
    // bounded: the rules of one finite program.
    pub(super) groupings: Vec<GroupingRule>,
}
pub(super) enum Event {
    Review(Inference<Id>),
    Done(Found),
}
/// What a round found.
pub(super) struct Found {
    /// The new facts.
    pub keys: Keys,
    /// How many rows were examined.
    pub matches: u64,
    /// What it found beside facts, if a rule has any.
    pub aside: Option<Aside>,
}
impl Derivation {
    /// Rows for the caller to review that can wait.
    const REVIEWS: usize = 256;
    /// A graph with so few rows is not worth more than one worker.
    const SMALL: u64 = 4096;

    pub(super) async fn start(
        env: &Arc<Env>,
        reading: Reading<'_>,
        reservations: Reservations,
    ) -> io::Result<Self> {
        let runs = reading.view.runs();
        let rows: u64 = runs.iter().map(|run| run.keys.rows()).sum();
        let workers = if rows > Self::SMALL {
            env.budget.workers()
        } else {
            1
        };
        Self::with(env, reading, reservations, workers).await
    }
    /// The facts of one match of a rule. It is the same one each time.
    pub(super) async fn first(
        env: &Arc<Env>,
        reading: Reading<'_>,
        hidden: Arc<[[Id; 3]]>,
    ) -> io::Result<Option<Premises<Id>>> {
        let reservations = Reservations {
            hidden,
            review: None,
            reports: true,
            counts: false,
        };
        let mut search = Self::with(env, reading, reservations, 1).await?;
        Ok(match search.next().await? {
            Event::Review(Inference {
                evidence: Evidence::Rule { premises, .. },
                ..
            }) => Some(premises),
            _ => None,
        })
    }
    async fn with(
        env: &Arc<Env>,
        reading: Reading<'_>,
        reservations: Reservations,
        workers: usize,
    ) -> io::Result<Self> {
        let mut derived = ColumnSession::with_storage(env.budget.plan(), env.clone()).distinct();
        for keys in &reading.known {
            derived = derived.without(keys.clone());
        }
        let (sender, reviewed) = mpsc::channel(Self::REVIEWS);
        // bounded: the rules of one finite program.
        let rules: Vec<_> = reading.rules.iter().map(Rule::over_rows).collect();
        let runs = Runs::new(reading.view, reading.earlier, reading.own.clone());
        let mut joins = Join::all(env, &rules, runs, reservations.reports).await?;
        if let Some((named, asked)) = &reading.asked {
            for join in &mut joins {
                join.written = Written::of(join.rule.id, asked, named);
            }
        }
        let gathered = || joins.iter().filter_map(|join| join.gathered.as_ref());
        let has_groups = gathered().any(Gathered::is_grouping);
        let writes = gathered().any(Gathered::writes);
        let has_paths = gathered().any(Gathered::is_path);
        let beside = has_paths.then_some(&reading.beside[..]);
        let aside = writes.then(|| Sorting::new(env, &reading.own, beside, has_groups));
        let sessions = (derived.fork(), aside.as_ref().map(Sorting::fork));
        let round = Arc::new(Round::new(
            env,
            joins,
            sessions,
            sender,
            reservations,
            reading.calculating,
        ));
        let count = workers.min(round.waiting().max(1));
        let mut workers = JoinSet::new();
        for _ in 0..count {
            workers.spawn(Worker::new(round.clone()).run());
        }
        Ok(Self {
            round,
            reviewed,
            workers,
            groupings: GroupingRule::each(reading.rules),
            derived: derived.with_workers(count),
            aside: aside.map(|aside| aside.with_workers(count)),
        })
    }
    pub(super) async fn next(&mut self) -> io::Result<Event> {
        loop {
            tokio::select! {
                Some(inference) = self.reviewed.recv() => return Ok(Event::Review(inference)),
                worker = self.workers.join_next() => match worker {
                    Some(ended) => {
                        let (derived, aside) = ended.map_err(io::Error::other)??;
                        self.derived.join(derived).await?;
                        if let (Some(all), Some(aside)) = (&mut self.aside, aside) {
                            all.join(aside).await?;
                        }
                    }
                    None => break,
                },
            }
        }
        // The last worker can have sent a row just before it ended.
        if let Ok(inference) = self.reviewed.try_recv() {
            return Ok(Event::Review(inference));
        }
        let fork = self.derived.fork();
        let keys = std::mem::replace(&mut self.derived, fork).finish().await?;
        let aside = match self.aside.take() {
            Some(aside) => Some(aside.finish().await?),
            None => None,
        };
        Ok(Event::Done(Found {
            keys,
            matches: self.round.matches.load(Ordering::Relaxed),
            aside,
        }))
    }
}
