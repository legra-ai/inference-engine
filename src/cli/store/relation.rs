//! The rows of one graph as sorted runs, newest last.
use super::{
    Env,
    key::{Key, KeyRange, Order},
    run::{Run, RunBuilder, RunCursor},
    sort::{Subtraction, merge},
};
use crate::cli::id::Id;
use std::{
    collections::HashSet,
    hash::RandomState,
    io,
    sync::{Arc, Weak},
};

/// Counts the runs that a relation ever got. A snapshot is an epoch: it has the
/// runs of every earlier one.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::cli) struct Epoch(u64);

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
pub(in crate::cli) struct View {
    levels: Arc<[Level]>,
    end: Epoch,
    _boundary: Arc<Epoch>,
}
impl View {
    pub fn runs(&self) -> Vec<Arc<Run>> {
        self.levels.iter().map(|level| level.run.clone()).collect()
    }
    /// The runs that an earlier view does not have.
    pub fn added(&self, earlier: &Self) -> Vec<Arc<Run>> {
        let added = self.levels.iter().filter(|l| l.first >= earlier.end);
        added.map(|level| level.run.clone()).collect()
    }
}

#[derive(Default)]
pub(super) struct Relation {
    levels: Vec<Level>,
    next: Epoch,
    // bounded: one per live view; the engine holds a fixed number.
    boundaries: Vec<Weak<Epoch>>,
    /// Rows added one at a time that are not in a run yet.
    // bounded: `Relation::waiting_limit` rows.
    waiting: HashSet<Key, RandomState>,
    /// How many of them were already reported as new.
    reported: u64,
}
impl Relation {
    pub fn waiting_limit(env: &Env) -> usize {
        // A hash set takes some three times the bytes of its keys.
        (env.budget.sorted_rows() / 4).min(256 * 1024)
    }
    pub fn runs(&self) -> Vec<Arc<Run>> {
        self.levels.iter().map(|level| level.run.clone()).collect()
    }
    pub fn rows(&self) -> u64 {
        self.levels.iter().map(|level| level.run.rows).sum()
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
        let range = KeyRange {
            first: key,
            last: key,
        };
        for level in self.levels.iter().rev() {
            let mut cursor = RunCursor::new(level.run.clone(), range);
            if cursor.next().await?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// The waiting rows that are new, as a run, and how many were reported before.
    pub async fn gather(&mut self, env: &Arc<Env>) -> io::Result<(Run, u64)> {
        let reported = std::mem::take(&mut self.reported);
        if self.waiting.is_empty() {
            return Ok((Run::default(), reported));
        }
        let mut keys: Vec<_> = self.waiting.drain().collect();
        keys.sort_unstable();
        Subtraction::new(&self.runs(), KeyRange::ALL)
            .retain_new(&mut keys)
            .await?;
        let mut builder = RunBuilder::new(env);
        builder.extend(&keys).await?;
        Ok((Run::new(builder.finish().await?), reported))
    }
    /// Add a run of rows that no other run has.
    pub fn push(&mut self, run: Arc<Run>) {
        self.levels.push(Level {
            run,
            first: self.next,
            last: self.next,
        });
        self.next.0 += 1;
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
        }
    }

    /// Merge runs of about the same size, so that their number stays logarithmic.
    pub async fn compact(&mut self, env: &Arc<Env>) -> io::Result<()> {
        /// Runs of one size that are merged together.
        const MERGED: usize = 6;
        const SMALLEST: u64 = 4096;
        loop {
            // No live view may lie between two merged runs.
            let ends: Vec<_> = self.boundaries.iter().filter_map(Weak::upgrade).collect();
            let last = ends.iter().map(|end| **end).max().unwrap_or_default();
            let start = self.levels.partition_point(|level| level.last < last);
            let recent = &self.levels[start..];
            let tier = |run: &Run| (run.rows / SMALLEST).max(1).ilog(4);
            let mut chosen = None;
            for largest in 0..=recent.iter().map(|l| tier(&l.run)).max().unwrap_or(0) {
                let small = recent.iter().rev();
                let count = small.take_while(|l| tier(&l.run) <= largest).count();
                if count >= MERGED {
                    chosen = Some(self.levels.len() - count);
                    break;
                }
            }
            let Some(from) = chosen else {
                return Ok(());
            };
            let merged = self.levels.split_off(from);
            let (first, last) = (merged[0].first, merged[merged.len() - 1].last);
            let runs = merged.into_iter().map(|level| level.run).collect();
            self.levels.push(Level {
                run: Arc::new(merge(env, runs, &[]).await?),
                first,
                last,
            });
        }
    }
}

/// Reads the rows of some runs that match a pattern.
pub(in crate::cli) struct PatternCursor {
    env: Arc<Env>,
    runs: std::vec::IntoIter<Arc<Run>>,
    pattern: [Option<Id>; 3],
    current: Option<Current>,
}
enum Current {
    Range(RunCursor, Order),
    /// The rows of one predicate and subject, one object after another.
    Objects {
        run: Arc<Run>,
        cursor: RunCursor,
        next: Key,
        seeks: usize,
    },
}
impl PatternCursor {
    /// Objects of one predicate to try before a run gets a copy by subject.
    const SEEKS: usize = 64;

    pub fn new(env: &Arc<Env>, runs: Vec<Arc<Run>>, pattern: [Option<Id>; 3]) -> Self {
        Self {
            env: env.clone(),
            runs: runs.into_iter(),
            pattern,
            current: None,
        }
    }
    async fn open(&self, run: Arc<Run>) -> io::Result<Current> {
        let order = Order::covering(&self.pattern);
        let range = order.range(&self.pattern);
        let [_, predicate, object] = self.pattern;
        if order == Order::Pso && object.is_none() {
            let predicate = Order::Pos.range(&[None, predicate, None]);
            return Ok(Current::Objects {
                cursor: RunCursor::new(run.clone(), predicate),
                run,
                next: predicate.first,
                seeks: 0,
            });
        }
        // Three bound terms need no copy: every order covers them.
        if order == Order::Pso {
            let range = Order::Pos.range(&self.pattern);
            return Ok(Current::Range(RunCursor::new(run, range), Order::Pos));
        }
        let run = run.ordered(&self.env, order, None).await?;
        Ok(Current::Range(RunCursor::new(run, range), order))
    }
    /// Replace `rows` with some matching rows. `false` at the end.
    pub async fn next(&mut self, rows: &mut Vec<[Id; 3]>) -> io::Result<bool> {
        rows.clear();
        loop {
            let ended = match &mut self.current {
                None => true,
                Some(Current::Range(cursor, order)) => match cursor.next().await? {
                    Some(keys) => {
                        rows.extend(keys.iter().map(|key| key.triple(*order)));
                        return Ok(true);
                    }
                    None => true,
                },
                Some(Current::Objects {
                    run,
                    cursor,
                    next,
                    seeks,
                }) => {
                    let subject = self.pattern[0].map_or(0, Id::number);
                    let mut ended = false;
                    loop {
                        if *seeks > Self::SEEKS {
                            let order = Order::Pso;
                            let predicate = self.pattern[1].map(Id::number);
                            let copy = run.ordered(&self.env, order, predicate).await?;
                            let range = order.range(&self.pattern);
                            // It has the rows that were found so far, too.
                            rows.clear();
                            let cursor = RunCursor::new(copy, range);
                            self.current = Some(Current::Range(cursor, order));
                            break;
                        }
                        *seeks += 1;
                        if !cursor.seek(*next).await? {
                            ended = true;
                            break;
                        }
                        let key = cursor.rest()[0];
                        let [p, object, s] = key.fields();
                        let wanted = Key::pack([p, object, subject]);
                        *next = match s.cmp(&subject) {
                            std::cmp::Ordering::Less => wanted,
                            std::cmp::Ordering::Equal => {
                                rows.push(key.triple(Order::Pos));
                                Key::pack([p, object + 1, 0])
                            }
                            std::cmp::Ordering::Greater => Key::pack([p, object + 1, 0]),
                        };
                    }
                    if ended && !rows.is_empty() {
                        self.current = None;
                        return Ok(true);
                    }
                    ended
                }
            };
            if ended {
                let Some(run) = self.runs.next() else {
                    return Ok(false);
                };
                self.current = Some(self.open(run).await?);
            }
        }
    }
}
