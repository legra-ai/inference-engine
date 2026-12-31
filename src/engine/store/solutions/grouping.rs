//! `GROUP BY`, and the aggregates of a query.
//!
//! There is one relation for all aggregates: a row for each solution and each different argument.
//! It is sorted by group, so that one pass has one group at a time.
use super::{
    bag::{Bag, Source},
    evaluation::Evaluation,
    frame::Frame,
    plan::Group,
    plan_grouping::{Argument, Grouping, Pass},
    rows::{Block, RowSession, Rows},
    slot::Slot,
};
use crate::{
    engine::id::Id,
    expressions::{Aggregated, Fold},
};
use std::{collections::HashMap, io, sync::Arc};

/// The columns behind those of the group: which argument it is, the place of its value among
/// all if the order counts, and the value.
const OWN: usize = 3;

/// A group that is not over yet.
struct Open {
    // bounded: by the text of one query.
    key: Vec<u64>,
    folds: Vec<Fold<u64>>,
}
impl Evaluation {
    /// One solution for each group, with its keys and aggregates.
    pub async fn grouped(
        &mut self,
        frame: &Arc<Frame>,
        group: &Arc<Group>,
        grouping: &Grouping,
    ) -> io::Result<Bag> {
        let mut bag = self.group(frame, group, grouping.mentioned()).await?;
        for (value, slot) in &grouping.calculated {
            let needed = grouping.mentioned();
            bag = Box::pin(self.bind(frame, bag, value, *slot, &needed)).await?;
        }
        let bag = frame.provide(&self.env, bag, &grouping.arguments()).await?;
        // A key without a column has no value, or the same one for all solutions of a start.
        let first = [Slot::Start]
            .into_iter()
            .chain(grouping.keys.iter().copied());
        // bounded: by the text of one query, as all columns here.
        let mut key: Vec<Slot> = Vec::new();
        for slot in first.filter(|slot| bag.has(*slot)) {
            if !key.contains(&slot) {
                key.push(slot);
            }
        }
        let passes = grouping.passes();
        let rows = self.arguments(frame, &bag, &key, grouping, &passes).await?;
        let mut columns = key.clone();
        columns.extend(grouping.aggregates.iter().map(|aggregate| aggregate.value));
        let mut found = self
            .folded(&rows, key.len(), grouping, &passes, columns)
            .await?;
        let is_key = |slot: &Slot| *slot == Slot::Start || grouping.keys.contains(slot);
        let certain = bag.certain.iter().copied().filter(is_key);
        // A group without solutions has the values from outside too.
        found.certain = certain.chain(frame.given.iter().copied()).collect();
        Ok(found)
    }
    async fn arguments(
        &mut self,
        frame: &Frame,
        bag: &Bag,
        key: &[Slot],
        grouping: &Grouping,
        passes: &[Pass],
    ) -> io::Result<Rows> {
        let mut session = RowSession::new(&self.env, key.len() + OWN);
        if grouping.is_always_there {
            // Rows of no argument, for the groups that have no solution.
            if key.is_empty() {
                session.push([]);
            } else {
                let sources = frame.starts.sources(&[Slot::Start]);
                let starts = &frame.starts;
                starts.copy_to(&mut session, &sources, |_| true).await?;
            }
        }
        if passes.is_empty() {
            let groups = bag.distinct(&self.env, key.to_vec()).await?;
            let sources = groups.sources(key);
            groups.copy_to(&mut session, &sources, |_| true).await?;
        }
        for (place, pass) in passes.iter().enumerate() {
            let mut columns = key.to_vec();
            match &pass.argument {
                Argument::Solutions(slots) if pass.is_distinct => {
                    let others = slots
                        .iter()
                        .filter(|slot| bag.has(**slot) && !key.contains(slot));
                    columns.extend(others);
                }
                Argument::Solutions(_) => {}
                Argument::Value(slot) => {
                    if bag.has(*slot) && !key.contains(slot) {
                        columns.push(*slot);
                    }
                }
            }
            let mut read = match pass.is_distinct {
                true => bag.distinct(&self.env, columns).await?,
                false => bag.clone(),
            };
            let value = match &pass.argument {
                Argument::Value(slot) => Some(*slot),
                Argument::Solutions(_) => None,
            };
            if let Some(slot) = value.filter(|slot| pass.has_order && read.has(*slot)) {
                read = self.beside_places(read, slot).await?;
            }
            let mut sources = read.sources(key);
            sources.push(Source::Value(place as u64 + 1));
            sources.extend(read.sources(&[Slot::Row]));
            let value = value.map_or(Source::Value(0), |slot| read.sources(&[slot])[0]);
            sources.push(value);
            read.copy_to(&mut session, &sources, |_| true).await?;
        }
        session.finish().await
    }
    async fn folded(
        &mut self,
        rows: &Rows,
        key: usize,
        grouping: &Grouping,
        passes: &[Pass],
        columns: Vec<Slot>,
    ) -> io::Result<Bag> {
        // Which argument each aggregate reads.
        let read = grouping.aggregates.iter().map(|aggregate| {
            let mut passes = passes.iter();
            let own = passes.position(|pass| pass.serves(aggregate));
            own.map_or(0, |place| place as u64 + 1)
        });
        // bounded: by the text of one query.
        let read: Vec<u64> = read.collect();
        let mut session = RowSession::new(&self.env, columns.len());
        let mut open: Option<Open> = None;
        let size = self.env.budget.texts().max(1);
        let mut rows = rows.cursor();
        while let Some(block) = rows.next().await? {
            for part in block.parts(size) {
                let terms = self
                    .calculator
                    .terms(Self::texts(part, key, passes))
                    .await?;
                // bounded: the groups of these rows.
                let mut done = Vec::new();
                for row in part.rows() {
                    if open.as_ref().is_none_or(|open| open.key != row[..key]) {
                        let folds = grouping.aggregates.iter();
                        let next = Open {
                            key: row[..key].to_vec(),
                            folds: folds.map(|aggregate| Fold::new(&aggregate.kind)).collect(),
                        };
                        done.extend(open.replace(next));
                    }
                    let folds = open.iter_mut().flat_map(|open| &mut open.folds);
                    for (fold, _) in folds.zip(&read).filter(|(_, pass)| **pass == row[key]) {
                        // No argument stands for the first aggregate.
                        let Some(pass) = row[key].checked_sub(1) else {
                            continue;
                        };
                        let value = row[key + 2];
                        let pass = &passes[pass as usize];
                        if pass.reads_text {
                            let term = terms.get(&Id::from_number(value));
                            fold.add(term.map(|term| (term, value)));
                        } else if value != 0 || matches!(pass.argument, Argument::Solutions(_)) {
                            fold.count();
                        }
                    }
                }
                self.leave(done, &mut session).await?;
            }
        }
        self.leave(open.into_iter().collect(), &mut session).await?;
        Bag::finish(session, columns).await
    }
    fn texts(part: Block<'_>, key: usize, passes: &[Pass]) -> Vec<Id> {
        let reads = |row: &&[u64]| {
            let pass = row[key].checked_sub(1);
            row[key + 2] != 0 && pass.is_some_and(|pass| passes[pass as usize].reads_text)
        };
        // bounded: one for each of these rows.
        let mut ids: Vec<_> = part.rows().filter(reads).map(|row| row[key + 2]).collect();
        ids.sort_unstable();
        ids.dedup();
        ids.into_iter().map(Id::from_number).collect()
    }
    /// Write groups that are over.
    async fn leave(&self, done: Vec<Open>, session: &mut RowSession) -> io::Result<()> {
        // bounded: the groups of some rows, as they are.
        let mut new = Vec::new();
        // Many groups have the same number of solutions.
        let mut counts = HashMap::new();
        let mut groups = Vec::with_capacity(done.len());
        for Open { key, folds } in done {
            let mut row: Vec<Result<u64, usize>> = key.into_iter().map(Ok).collect();
            for fold in folds {
                let count = fold.counted();
                if let Some(place) = count.and_then(|count| counts.get(&count)) {
                    row.push(Err(*place));
                    continue;
                }
                row.push(match fold.finish() {
                    Some(Aggregated::Known(id)) => Ok(id),
                    Some(Aggregated::New(term)) => {
                        new.push(term);
                        let place = new.len() - 1;
                        counts.extend(count.map(|count| (count, place)));
                        Err(place)
                    }
                    None => Ok(0),
                });
            }
            groups.push(row);
        }
        let new = self.calculator.enter_calculated(new.iter()).await?;
        for row in groups {
            let values = row.into_iter();
            session.push(values.map(|value| value.unwrap_or_else(|place| new[place].number())));
        }
        session.settle().await
    }
}
