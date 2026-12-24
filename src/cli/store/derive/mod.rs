//! Applies compiled rules to whole runs, on every worker.
//!
//! Work is split by the rows that drive a join. The rows that a premise binds are
//! collected, sorted by what the next premise looks for, and looked up in one pass
//! over each run. Each worker sorts what it derives and drops duplicates; one merge
//! then combines the workers' rows without the known ones. The result is a set, so it
//! does not depend on which worker did what.
#[cfg(test)]
mod cyclic;
mod join;
mod lookup;
mod presence;
mod restated;
mod round;
mod rule;
mod table;
#[cfg(test)]
mod tests;
mod triangle;
mod worker;
use super::{
    Env,
    key::Key,
    relation::View,
    run::{KeySession, Keys},
};
use crate::{
    cli::id::Id,
    reasoning::{Inference, program::Rule},
};
use join::Join;
use presence::Runs;
pub(super) use round::Reservations;
use round::Round;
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
pub(in crate::cli) struct Derivation {
    round: Arc<Round>,
    reviewed: mpsc::Receiver<Inference<Id>>,
    workers: JoinSet<io::Result<KeySession>>,
    derived: KeySession,
}
pub(super) enum Event {
    Review(Inference<Id>),
    /// The new rows, and how many rows were examined.
    Done(Keys, u64),
}
impl Derivation {
    /// Rows for the caller to review that can wait.
    const REVIEWS: usize = 256;
    /// A graph with so few rows is not worth more than one worker.
    const SMALL: u64 = 4096;

    pub(super) async fn start(
        env: &Arc<Env>,
        rules: &[Rule<Id>],
        view: &View,
        earlier: Option<&View>,
        reservations: Reservations,
    ) -> io::Result<Self> {
        let mut derived = ColumnSession::with_storage(env.budget.plan(), env.clone()).distinct();
        for run in view.runs() {
            derived = derived.without(run.keys.clone());
        }
        let rows: u64 = view.runs().iter().map(|run| run.keys.rows()).sum();
        let workers = if rows > Self::SMALL {
            env.budget.workers()
        } else {
            1
        };
        let (sender, reviewed) = mpsc::channel(Self::REVIEWS);
        // bounded: the rules of one finite program.
        let rules: Vec<_> = rules.iter().map(Rule::over_rows).collect();
        let joins = Join::all(env, &rules, Runs::new(view, earlier), reservations.reports).await?;
        let round = Round::new(env, joins, derived.fork(), sender, reservations);
        let round = Arc::new(round);
        let count = workers.min(round.waiting().max(1));
        let mut workers = JoinSet::new();
        for _ in 0..count {
            workers.spawn(Worker::new(round.clone()).run());
        }
        Ok(Self {
            round,
            reviewed,
            workers,
            derived: derived.with_workers(count),
        })
    }
    pub(super) async fn next(&mut self) -> io::Result<Event> {
        loop {
            tokio::select! {
                Some(inference) = self.reviewed.recv() => return Ok(Event::Review(inference)),
                worker = self.workers.join_next() => match worker {
                    Some(derived) => {
                        self.derived.join(derived.map_err(io::Error::other)??).await?;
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
        Ok(Event::Done(
            keys,
            self.round.matches.load(Ordering::Relaxed),
        ))
    }
}
