//! How the rows for some partial matches are found in a run.
use super::{
    super::{
        key::{KeyRange, Order},
        run::{Copied, KeyCursor, Keys, Run},
    },
    join::Join,
    round::Round,
    table::Table,
};
use std::{collections::VecDeque, io, sync::Arc};

/// Cursors that keep the rows they read last, and copies of runs in other orders.
#[derive(Default)]
pub(super) struct Cursors {
    // bounded: `Cursors::MOST` cursors.
    open: VecDeque<(Keys, KeyCursor)>,
    /// The list of copies of a run has a lock, which every probe would take.
    // bounded: a few times `Cursors::MOST` copies.
    copies: VecDeque<(Arc<Run>, Copied, Keys)>,
}
impl Cursors {
    const MOST: usize = 16;
    pub async fn ordered(
        &mut self,
        round: &Round,
        run: &Arc<Run>,
        copied: Copied,
    ) -> io::Result<Keys> {
        if copied.order == Order::Pos {
            return Ok(run.keys.clone());
        }
        let known = self
            .copies
            .iter()
            .find(|(source, wanted, _)| Arc::ptr_eq(source, run) && *wanted == copied);
        if let Some((_, _, keys)) = known {
            return Ok(keys.clone());
        }
        let keys = run.ordered(&round.env, copied).await?;
        if self.copies.len() == 4 * Self::MOST {
            self.copies.pop_front();
        }
        self.copies.push_back((run.clone(), copied, keys.clone()));
        Ok(keys)
    }
    pub fn take(&mut self, keys: &Keys) -> KeyCursor {
        // The last one that was given back: who reads two parts of a run in turn then gets
        // the cursor that is near.
        let known = self.open.iter().rposition(|(other, _)| other.is_same(keys));
        let known = known.and_then(|index| self.open.remove(index));
        known.map_or_else(|| keys.cursor(), |(_, cursor)| cursor)
    }
    pub fn give(&mut self, keys: Keys, cursor: KeyCursor) {
        if self.open.len() == Self::MOST {
            self.open.pop_front();
        }
        self.open.push_back((keys, cursor));
    }
}

/// The rows that a partial match looks for, and its place in the group.
pub(super) type Wanted = (KeyRange, u32);

/// How the next premise is looked up for some partial matches.
pub(super) struct Lookup {
    pub order: Order,
    /// Sorted.
    // bounded: the partial matches of one group.
    pub wanted: Vec<Wanted>,
}
impl Lookup {
    pub fn new(join: &Join, depth: usize, group: &Table) -> Self {
        let step = &join.steps[depth];
        let order = step.order();
        let ranges = group.rows().zip(0..);
        let mut wanted: Vec<_> = ranges
            .map(|(bindings, place)| (order.range(&step.pattern(bindings)), place))
            .collect();
        wanted.sort_unstable_by_key(|(range, place)| (range.first, *place));
        Self { order, wanted }
    }
    /// The copies of a run that have rows for the partial matches, with these.
    pub fn copies_of(&self, run: &Run) -> impl Iterator<Item = (Copied, &[Wanted])> {
        // Most runs have no row of a rare predicate, and then need no copy.
        self.copies().filter(|(copied, _)| {
            let of_predicate = copied.predicate.map(|p| KeyRange::prefix(&[p]));
            of_predicate.is_none_or(|range| run.keys.estimate(range) > 0)
        })
    }
    /// Partial matches that one copy of a run serves. A copy by subject has the rows of one
    /// predicate.
    fn copies(&self) -> impl Iterator<Item = (Copied, &[Wanted])> {
        let predicate =
            |range: &KeyRange| (self.order == Order::Pso).then(|| range.first.fields()[0]);
        let parts = self
            .wanted
            .chunk_by(move |(a, _), (b, _)| predicate(a) == predicate(b));
        parts.map(move |part| {
            let copied = Copied {
                order: self.order,
                predicate: predicate(&part[0].0),
            };
            (copied, part)
        })
    }
}
