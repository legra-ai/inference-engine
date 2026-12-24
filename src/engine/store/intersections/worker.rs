//! One task that takes candidates through the classes of their lists.
use super::{
    super::{
        key::{Key, Order},
        run::{KeyCursor, KeySession, Run},
    },
    candidate::{Candidate, Found},
    drives::{Drives, Part},
    plan::Plan,
};
use crate::engine::id::Id;
use std::{io, sync::Arc};

pub(super) struct Worker {
    plan: Arc<Plan>,
    drives: Arc<Drives>,
    derived: KeySession,
    /// Read the members that are candidates.
    // bounded: one per run.
    driving: Vec<KeyCursor>,
    /// Look for candidates.
    // bounded: one per run.
    asking: Vec<KeyCursor>,
    // bounded: `most` candidates.
    candidates: Vec<Candidate>,
    most: usize,
    matches: u64,
}
impl Worker {
    /// It takes at most this many candidates together. More need fewer passes over the rows.
    pub const CANDIDATES: usize = if cfg!(test) { 1 << 9 } else { 1 << 16 };

    pub fn new(plan: Arc<Plan>, drives: Arc<Drives>, derived: KeySession, most: usize) -> Self {
        let cursors = |runs: &[Arc<Run>]| runs.iter().map(|run| run.keys.cursor()).collect();
        Self {
            driving: cursors(&drives.runs),
            asking: cursors(&plan.runs),
            plan,
            drives,
            derived,
            candidates: Vec::new(),
            most,
            matches: 0,
        }
    }
    /// What follows from some parts, and how many rows and candidates were looked at.
    pub async fn run(mut self, parts: Vec<Part>) -> io::Result<(KeySession, u64)> {
        for part in parts {
            self.read(&part).await?;
        }
        self.ask().await?;
        self.derived.flush().await?;
        Ok((self.derived, self.matches))
    }
    async fn read(&mut self, part: &Part) -> io::Result<()> {
        self.driving[part.run].restart(part.range);
        // bounded: one block of rows.
        let mut things: Vec<u64> = Vec::new();
        while let Some(rows) = self.driving[part.run].next().await? {
            self.matches += rows.len() as u64;
            things.clear();
            things.extend(rows.iter().map(|row| row.fields()[2]));
            for thing in &things {
                if self.plan.hides(part.class, *thing) {
                    continue;
                }
                for place in 0..self.drives.of(part).len() {
                    if self.candidates.len() == self.most {
                        self.ask().await?;
                    }
                    let list = self.drives.of(part)[place].list;
                    self.candidates
                        .push(Candidate::new(part.class, *thing, list));
                }
            }
        }
        Ok(())
    }
    /// Find out which candidates are in every class of their list, and forget them all.
    async fn ask(&mut self) -> io::Result<()> {
        let mut candidates = std::mem::take(&mut self.candidates);
        let mut done = self.drives.done;
        while !candidates.is_empty() {
            // bounded: the candidates.
            let mut members = Vec::new();
            candidates.retain_mut(|candidate| {
                if let Some(class) = self.plan.test(candidate.list(), done) {
                    *candidate = candidate.of_class(class);
                    return true;
                }
                let [thing, class] = [
                    Id::from_number(candidate.thing()),
                    self.plan.class(candidate.list()),
                ];
                members.push(Key::new(Order::Pos, [thing, self.plan.rdf_type, class]));
                false
            });
            self.derived.extend(&members).await?;
            candidates.sort_unstable();
            candidates.dedup();
            self.keep_members(&mut candidates).await?;
            done += 1;
        }
        self.candidates = candidates;
        Ok(())
    }
    /// Drop the candidates that are not in the class that is asked for.
    async fn keep_members(&mut self, candidates: &mut Vec<Candidate>) -> io::Result<()> {
        let [Some(first), Some(last)] = [candidates.first(), candidates.last()] else {
            return Ok(());
        };
        self.matches += candidates.len() as u64;
        let plan = &self.plan;
        let key = |candidate: Candidate| plan.classes.key(candidate.class(), candidate.thing());
        let range = key(*first)..=key(*last);
        let mut found = Found::none(candidates.len());
        for (run, rows) in plan.runs.iter().zip(&mut self.asking) {
            if run.keys.estimate(range.clone()) == 0 {
                continue;
            }
            rows.restart(range.clone());
            let mut next = 0;
            while let Some(candidate) = candidates.get(next)
                && let Some(rows) = rows.seek(&key(*candidate)).await?
            {
                next = found.look(candidates, next, rows, key);
            }
        }
        let mut place = 0;
        candidates.retain(|candidate| {
            place += 1;
            found.has(place - 1) && !plan.hides(candidate.class(), candidate.thing())
        });
        Ok(())
    }
}
