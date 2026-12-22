//! Reads the rows of some runs that match a pattern.
use super::{
    Env,
    key::{Key, KeyRange, Order},
    run::{Copied, KeyCursor, Run},
};
use crate::cli::id::Id;
use std::{cmp::Ordering, io, sync::Arc};

pub(in crate::cli) struct PatternCursor {
    env: Arc<Env>,
    runs: std::vec::IntoIter<Arc<Run>>,
    pattern: [Option<Id>; 3],
    current: Option<Current>,
    /// Cursors that stay open for the next pattern.
    kept: Option<Kept>,
}
/// The rows of one predicate by subject, for one subject after the other.
struct Kept {
    predicate: Id,
    // bounded: the runs of a view.
    cursors: Vec<KeyCursor>,
    /// The cursor that is read next.
    place: usize,
    range: KeyRange,
}
impl Kept {
    async fn open(env: &Arc<Env>, runs: Vec<Arc<Run>>, predicate: Id) -> io::Result<Self> {
        let copied = Copied {
            order: Order::Pso,
            predicate: Some(predicate.number()),
        };
        let range = KeyRange::prefix(&[predicate.number()]);
        let mut cursors = Vec::with_capacity(runs.len());
        for run in runs {
            // Most runs have no row of a rare predicate.
            if run.keys.estimate(range) > 0 {
                cursors.push(run.ordered(env, copied).await?.cursor());
            }
        }
        Ok(Self {
            predicate,
            cursors,
            place: 0,
            range,
        })
    }
    fn restart(&mut self, subject: Id) {
        self.place = 0;
        self.range = Order::Pso.range(&[Some(subject), Some(self.predicate), None]);
        if let Some(cursor) = self.cursors.first_mut() {
            cursor.restart(self.range);
        }
    }
    async fn next(&mut self, rows: &mut Vec<[Id; 3]>) -> io::Result<bool> {
        while let Some(cursor) = self.cursors.get_mut(self.place) {
            if let Some(keys) = cursor.next().await? {
                rows.extend(keys.iter().map(|key| key.triple(Order::Pso)));
                return Ok(true);
            }
            self.place += 1;
            if let Some(cursor) = self.cursors.get_mut(self.place) {
                cursor.restart(self.range);
            }
        }
        Ok(false)
    }
}
enum Current {
    Range(KeyCursor, Order),
    Objects(Objects),
}
/// Finds the objects of one predicate and subject without a copy by subject: it
/// asks each object for the subject. A run with many objects gets a copy after all.
struct Objects {
    run: Arc<Run>,
    cursor: KeyCursor,
    next: Key,
    subject: u64,
    // bounded: `Objects::SEEKS` rows.
    found: Vec<[Id; 3]>,
}
impl Objects {
    /// Objects to try before the copy is made.
    const SEEKS: usize = 64;

    fn new(run: Arc<Run>, predicate: Option<Id>, subject: Id) -> Self {
        let range = Order::Pos.range(&[None, predicate, None]);
        Self {
            cursor: run.keys.range(range),
            run,
            next: range.first,
            subject: subject.number(),
            found: Vec::new(),
        }
    }
    /// Whether every object was asked.
    async fn search(&mut self) -> io::Result<bool> {
        for _ in 0..Self::SEEKS {
            let Some(rest) = self.cursor.seek(&self.next).await? else {
                return Ok(true);
            };
            let key = rest[0];
            let [predicate, object, subject] = key.fields();
            let after = Key::pack([predicate, object + 1, 0]);
            self.next = match subject.cmp(&self.subject) {
                Ordering::Less => Key::pack([predicate, object, self.subject]),
                Ordering::Equal => {
                    self.found.push(key.triple(Order::Pos));
                    after
                }
                Ordering::Greater => after,
            };
        }
        Ok(false)
    }
}
impl PatternCursor {
    pub(super) fn new(env: &Arc<Env>, runs: Vec<Arc<Run>>, pattern: [Option<Id>; 3]) -> Self {
        Self {
            env: env.clone(),
            runs: runs.into_iter(),
            pattern,
            current: None,
            kept: None,
        }
    }
    /// Read another pattern of the same runs. When the values of one predicate are asked
    /// for a second subject, the cursors stay open: the next one is mostly near.
    pub(super) async fn again(
        self,
        runs: Vec<Arc<Run>>,
        pattern: [Option<Id>; 3],
    ) -> io::Result<Self> {
        let [Some(subject), Some(predicate), None] = pattern else {
            return Ok(Self::new(&self.env, runs, pattern));
        };
        let mut kept = match self.kept {
            Some(kept) if kept.predicate == predicate => kept,
            _ => Kept::open(&self.env, runs, predicate).await?,
        };
        kept.restart(subject);
        Ok(Self {
            kept: Some(kept),
            ..Self::new(&self.env, Vec::new(), pattern)
        })
    }
    async fn copy(&self, run: &Run, copied: Copied) -> io::Result<Current> {
        let keys = run.ordered(&self.env, copied).await?;
        let range: KeyRange = copied.order.range(&self.pattern);
        Ok(Current::Range(keys.range(range), copied.order))
    }
    async fn open(&self, run: Arc<Run>) -> io::Result<Current> {
        let [subject, predicate, object] = self.pattern;
        let order = match Order::covering(&self.pattern) {
            // Three bound terms need no copy: every order covers them.
            Order::Pso if object.is_some() => Order::Pos,
            Order::Pso => {
                let subject = subject.unwrap_or(Id::MIN);
                return Ok(Current::Objects(Objects::new(run, predicate, subject)));
            }
            order => order,
        };
        let whole = Copied {
            order,
            predicate: None,
        };
        self.copy(&run, whole).await
    }
    /// Replace `rows` with some matching rows. `false` at the end.
    pub async fn next(&mut self, rows: &mut Vec<[Id; 3]>) -> io::Result<bool> {
        rows.clear();
        if let Some(kept) = &mut self.kept {
            return kept.next(rows).await;
        }
        loop {
            match self.current.take() {
                Some(Current::Range(mut cursor, order)) => {
                    if let Some(keys) = cursor.next().await? {
                        rows.extend(keys.iter().map(|key| key.triple(order)));
                        self.current = Some(Current::Range(cursor, order));
                        return Ok(true);
                    }
                }
                Some(Current::Objects(mut objects)) => {
                    if objects.search().await? {
                        if !objects.found.is_empty() {
                            *rows = objects.found;
                            return Ok(true);
                        }
                    } else {
                        // The copy has the rows that were found so far, too.
                        let copied = Copied {
                            order: Order::Pso,
                            predicate: self.pattern[1].map(Id::number),
                        };
                        self.current = Some(self.copy(&objects.run, copied).await?);
                        continue;
                    }
                }
                None => {}
            }
            let Some(run) = self.runs.next() else {
                return Ok(false);
            };
            self.current = Some(self.open(run).await?);
        }
    }
}
