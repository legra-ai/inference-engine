//! The rows of one graph as sorted runs, newest last.
use super::{
    Env,
    key::{Key, KeyRange},
    run::{KeySession, Keys, Run},
};
use std::{
    collections::HashSet,
    io,
    ops::Range,
    sync::{Arc, Weak},
};

/// Counts the runs that a relation ever got. A snapshot is an epoch: it has the
/// runs of every earlier one.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
struct Epoch(u64);

#[derive(Clone)]
struct Level {
    run: Arc<Run>,
    first: Epoch,
    last: Epoch,
}

/// The rows that a graph had at one moment.
///
/// Runs never change, so this is a list of them. The list also keeps the relation
/// from merging a run that it has with one that it lacks, so that the rows added
/// between two views stay separate.
#[derive(Clone)]
pub(crate) struct View {
    levels: Arc<[Level]>,
    end: Epoch,
    _boundary: Arc<Epoch>,
    /// What the triple terms of the graph have, if a rule reads that.
    structures: Option<Arc<Self>>,
    /// The facts of the input alone, if a rule reads them.
    input: Option<Arc<Self>>,
}
impl View {
    pub(super) fn with_input(self, input: Self) -> Self {
        Self {
            input: Some(Arc::new(input)),
            ..self
        }
    }
    pub(super) fn input(&self) -> Option<&Self> {
        self.input.as_deref()
    }
    pub(super) fn with_structures(self, structures: Self) -> Self {
        Self {
            structures: Some(Arc::new(structures)),
            ..self
        }
    }
    /// See [`Structures`](super::structures::Structures).
    pub(super) fn structures(&self) -> Option<&Self> {
        self.structures.as_deref()
    }
    pub(super) fn runs(&self) -> Vec<Arc<Run>> {
        self.levels.iter().map(|level| level.run.clone()).collect()
    }
    /// The same with other runs, each instead of the one at its place.
    pub(super) fn with_runs(self, runs: Vec<Arc<Run>>) -> Self {
        let levels = self.levels.iter().zip(runs);
        let levels = levels.map(|(level, run)| Level {
            run,
            ..level.clone()
        });
        Self {
            levels: levels.collect(),
            ..self
        }
    }
    /// The rows that this view still has of an earlier one.
    pub(super) fn before(&self, earlier: &Self) -> Vec<Arc<Run>> {
        let before = self.levels.iter().filter(|l| l.first < earlier.end);
        before.map(|level| level.run.clone()).collect()
    }
    /// The runs that an earlier view does not have.
    pub(super) fn added(&self, earlier: &Self) -> Vec<Arc<Run>> {
        let added = self.levels.iter().filter(|l| l.first >= earlier.end);
        added.map(|level| level.run.clone()).collect()
    }
}

#[derive(Default)]
pub(super) struct Relation {
    // bounded: some for each power of four of the rows, and those between live views.
    levels: Vec<Level>,
    next: Epoch,
    // bounded: one per live view; the engine holds a fixed number.
    boundaries: Vec<Weak<Epoch>>,
    /// Rows added one at a time that are not in a run yet.
    // bounded: `Relation::waiting_limit` rows.
    waiting: HashSet<Key>,
    /// How many of them were already reported as new.
    reported: u64,
}
impl Relation {
    pub fn waiting_limit(env: &Env) -> usize {
        // A hash set takes some three times the bytes of its keys.
        (env.budget.sorted_rows() / 4).min(256 * 1024)
    }
    pub fn is_empty(&self) -> bool {
        self.levels.is_empty() && self.waiting.is_empty()
    }
    #[cfg(test)]
    pub fn rows(&self) -> u64 {
        self.levels.iter().map(|level| level.run.keys.rows()).sum()
    }
    /// Start to sort rows, of which only those are kept that this does not have.
    pub fn others(&self, mut session: KeySession) -> KeySession {
        for level in &self.levels {
            session = session.without(level.run.keys.clone());
        }
        session
    }
    pub fn wait(&mut self, key: Key) -> usize {
        self.waiting.insert(key);
        self.waiting.len()
    }
    pub fn report(&mut self) {
        self.reported += 1;
    }
    pub async fn contains(&self, key: Key) -> io::Result<bool> {
        if self.waiting.contains(&key) {
            return Ok(true);
        }
        let only = KeyRange {
            first: key,
            last: key,
        };
        for level in self.levels.iter().rev() {
            if level.run.keys.range(only).next().await?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// The waiting rows that are new, as a run, and how many were reported before.
    pub async fn gather(&mut self, env: &Arc<Env>) -> io::Result<Option<(Keys, u64)>> {
        if self.waiting.is_empty() {
            return Ok(None);
        }
        let mut session = self.others(env.sort());
        // bounded: `Relation::waiting_limit` rows.
        let keys: Vec<_> = self.waiting.drain().collect();
        session.extend(&keys).await?;
        let reported = std::mem::take(&mut self.reported);
        Ok(Some((session.finish().await?, reported)))
    }
    /// Add rows that no other run has.
    pub async fn push(&mut self, env: &Arc<Env>, keys: Keys) -> io::Result<()> {
        if keys.is_empty() {
            return Ok(());
        }
        self.levels.push(Level {
            run: Run::new(keys),
            first: self.next,
            last: self.next,
        });
        self.next.0 += 1;
        self.compact(env).await
    }
    /// The runs, each at its place for [`Self::replace`]. Rows that wait are in none.
    pub fn runs(&self) -> impl Iterator<Item = (usize, Keys)> + '_ {
        let runs = self.levels.iter().map(|level| level.run.keys.clone());
        runs.enumerate()
    }
    /// Put runs with fewer rows in the places of others. The rows that are left are as
    /// old as before. Views keep what they have.
    pub fn replace(&mut self, smaller: Vec<(usize, Keys)>) {
        for (place, keys) in smaller {
            self.levels[place].run = Run::new(keys);
        }
        self.levels.retain(|level| !level.run.keys.is_empty());
    }
    /// These rows on top of `base`, a run of other rows, and a view of only that.
    pub async fn on(self, env: &Arc<Env>, base: Keys) -> io::Result<(Self, View)> {
        let mut all = Self::default();
        all.push(env, base).await?;
        let view = all.view();
        for level in self.levels {
            all.push(env, level.run.keys.clone()).await?;
        }
        all.waiting = self.waiting;
        all.reported = self.reported;
        Ok((all, view))
    }
    pub fn view(&mut self) -> View {
        self.boundaries
            .retain(|boundary| boundary.strong_count() > 0);
        let boundary = Arc::new(self.next);
        self.boundaries.push(Arc::downgrade(&boundary));
        View {
            levels: self.levels.as_slice().into(),
            end: self.next,
            _boundary: boundary,
            structures: None,
            input: None,
        }
    }

    /// The runs to merge next, so that the number of runs stays logarithmic.
    ///
    /// Views stay alive while rounds go on, so the runs between two of them are merged too.
    fn mergeable(&self) -> Option<Range<usize>> {
        // No live view may lie between two merged runs.
        let ends = self.boundaries.iter().filter_map(Weak::upgrade);
        // bounded: one per live view; the engine holds a fixed number.
        let mut places: Vec<_> = ends
            .map(|end| self.levels.partition_point(|level| level.last < *end))
            .chain([0, self.levels.len()])
            .collect();
        places.sort_unstable();
        let mut parts = places.windows(2).rev();
        parts.find_map(|part| {
            let count = Self::mergeable_last(&self.levels[part[0]..part[1]])?;
            Some(part[1] - count..part[1])
        })
    }
    /// How many of the last of these runs to merge.
    fn mergeable_last(levels: &[Level]) -> Option<usize> {
        /// Runs of about one size that are merged together.
        const MERGED: usize = 6;
        const SMALLEST: u64 = 4096;
        let tier = |level: &Level| (level.run.keys.rows() / SMALLEST).max(1).ilog(4);
        // bounded: the runs of a relation.
        let tiers: Vec<_> = levels.iter().map(tier).collect();
        let largest = tiers.iter().max().copied().unwrap_or_default();
        (0..=largest).find_map(|most| {
            let small = tiers.iter().rev().take_while(|tier| **tier <= most);
            let count = small.count();
            (count >= MERGED).then_some(count)
        })
    }
    async fn compact(&mut self, env: &Arc<Env>) -> io::Result<()> {
        while let Some(part) = self.mergeable() {
            let mut session: KeySession = env.sort();
            for level in &self.levels[part.clone()] {
                session.push_run(level.run.keys.clone());
            }
            let merged = Level {
                run: Run::new(session.finish().await?),
                first: self.levels[part.start].first,
                last: self.levels[part.end - 1].last,
            };
            self.levels.splice(part, [merged]);
        }
        Ok(())
    }
}
