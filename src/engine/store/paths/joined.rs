use crate::engine::store::{
    Env,
    key::{KeyRange, Order},
    run::{Copied, KeyCursor, Run},
};
use std::{io, sync::Arc};

/// Finds the rows of one predicate for one second field after the other, by one pass over
/// each run. The fields have to come in order.
pub(in crate::engine::store) struct Joined {
    predicate: u64,
    // bounded: the runs of a view that have the predicate.
    cursors: Vec<KeyCursor>,
    /// The cursor that is read next.
    place: usize,
    range: KeyRange,
}
impl Joined {
    /// `order` starts with the predicate.
    pub async fn open(
        env: &Arc<Env>,
        runs: &[Arc<Run>],
        order: Order,
        predicate: u64,
    ) -> io::Result<Self> {
        let range = KeyRange::prefix(&[predicate]);
        let copied = Copied {
            order,
            predicate: (order != Order::Pos).then_some(predicate),
        };
        let mut cursors = Vec::new();
        for run in runs {
            if run.keys.estimate(range) > 0 {
                cursors.push(run.ordered(env, copied).await?.range(range));
            }
        }
        Ok(Self {
            predicate,
            place: cursors.len(),
            cursors,
            range,
        })
    }
    /// Start over, for a field that comes before the last one.
    pub fn restart(&mut self) {
        let range = KeyRange::prefix(&[self.predicate]);
        for cursor in &mut self.cursors {
            cursor.restart(range);
        }
    }
    pub fn find(&mut self, field: u64) {
        self.place = 0;
        self.range = KeyRange::prefix(&[self.predicate, field]);
    }
    /// Replace `found` with some third fields of the rows. `false` at the end.
    pub async fn next(&mut self, found: &mut Vec<u64>) -> io::Result<bool> {
        found.clear();
        while let Some(cursor) = self.cursors.get_mut(self.place) {
            let rows = cursor.seek(&self.range.first).await?.unwrap_or_default();
            let count = rows.partition_point(|row| *row <= self.range.last);
            if count > 0 {
                found.extend(rows[..count].iter().map(|row| row.fields()[2]));
                cursor.consume(count);
                return Ok(true);
            }
            self.place += 1;
        }
        Ok(false)
    }
}
