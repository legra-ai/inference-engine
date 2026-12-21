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
        }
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
