use super::super::{
    Env,
    key::{Key, KeyRange, Order},
    run::{Copied, KeyCursor, Run},
};
use crate::engine::id::Id;
use std::{io, sync::Arc};

/// Finds the rows that start with some fields, by one pass over each run. What is looked for
/// has to come in order.
pub(in crate::engine::store) struct Lookup {
    order: Order,
    // bounded: the runs of a view.
    cursors: Vec<KeyCursor>,
    /// The cursor that is read next.
    place: usize,
    range: KeyRange,
}
impl Lookup {
    /// With a predicate, only its rows can be found.
    pub async fn open(
        env: &Arc<Env>,
        runs: &[Arc<Run>],
        order: Order,
        predicate: Option<u64>,
    ) -> io::Result<Self> {
        let known = predicate.map(|predicate| KeyRange::prefix(&[predicate]));
        // The other orders do not start with it.
        let copied = Copied {
            order,
            predicate: predicate.filter(|_| order == Order::Pso),
        };
        let mut cursors = Vec::new();
        for run in runs {
            if known.is_none_or(|range| run.keys.estimate(range) > 0) {
                cursors.push(run.ordered(env, copied).await?.cursor());
            }
        }
        Ok(Self {
            order,
            place: cursors.len(),
            cursors,
            range: KeyRange::ALL,
        })
    }
    pub fn find(&mut self, fields: &[u64]) {
        self.place = 0;
        self.range = KeyRange::prefix(fields);
    }
    /// Look for the same as before, or for something that comes earlier.
    pub fn find_again(&mut self, fields: &[u64]) {
        self.find(fields);
        for cursor in &mut self.cursors {
            cursor.restart(KeyRange {
                last: Key::MAX,
                ..self.range
            });
        }
    }
    /// Replace `found` with some of the statements. `false` at the end.
    pub async fn next(&mut self, found: &mut Vec<[Id; 3]>) -> io::Result<bool> {
        found.clear();
        while let Some(cursor) = self.cursors.get_mut(self.place) {
            let rows = cursor.seek(&self.range.first).await?.unwrap_or_default();
            let count = rows.partition_point(|row| *row <= self.range.last);
            if count > 0 {
                let rows = rows[..count].iter().map(|row| row.triple(self.order));
                // Inferred tuples can be something that no statement can say.
                found.extend(rows.filter(Id::are_rdf));
                cursor.consume(count);
                if found.is_empty() {
                    continue;
                }
                return Ok(true);
            }
            self.place += 1;
        }
        Ok(false)
    }
}
