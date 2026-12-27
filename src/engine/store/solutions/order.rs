//! `ORDER BY`, and what `OFFSET` and `LIMIT` leave.
use super::{
    bag::{Bag, Source},
    evaluation::Evaluation,
    frame::Frame,
    plan::{Slice, SortKey},
    ranks::Names,
    rows::{RowSession, Rows},
    slot::{Slot, Slots},
};
use std::io;

/// How the solutions of each start are put in order, and which are left.
///
/// Where the keys do not decide, the terms of the solutions do, in the order that the keys have.
/// So `LIMIT` leaves the same solutions in each run, with any memory and number of workers.
pub(super) struct Ordering<'o> {
    pub keys: &'o [SortKey],
    pub is_distinct: bool,
    pub slice: Option<Slice>,
    /// The columns that solutions have afterwards.
    pub own: &'o Slots,
    /// Whether the first column is the place of a solution among all.
    pub is_numbered: bool,
}
impl Evaluation {
    pub async fn ordered(
        &mut self,
        frame: &Frame,
        found: Bag,
        ordering: &Ordering<'_>,
    ) -> io::Result<Bag> {
        let env = self.env.clone();
        let keys: Slots = ordering.keys.iter().map(|key| key.slot).collect();
        let read = &keys | ordering.own;
        let found = frame.provide(&env, found, &read).await?;
        let found = frame.per_start(&env, found).await?;
        let certain = found.certain.clone();
        // A variable without a column has no value anywhere, so it decides nothing.
        let keys = ordering.keys.iter().filter(|key| found.has(key.slot));
        // bounded: by the text of one query, as all columns here.
        let keys: Vec<_> = keys.copied().collect();
        let own: Vec<_> = ordering.own.iter().copied().collect();
        let own: Vec<_> = own.into_iter().filter(|slot| found.has(*slot)).collect();
        let sorted_by: Vec<_> = keys.iter().map(|key| key.slot).collect();
        let present: Slots = sorted_by.iter().chain(&own).copied().collect();
        let is_read = |slot| slot == Slot::Start || present.contains(&slot);
        let first = [&[Slot::Start][..], &sorted_by].concat();
        let columns = Bag::arranged(found.columns.iter().copied(), is_read, &first);
        let found = found.with_columns(&env, columns.clone()).await?;

        let names = self.places(&found, &present).await?;
        let downwards: Slots = keys
            .iter()
            .filter(|k| k.descending)
            .map(|k| k.slot)
            .collect();
        let renamed = Renamed {
            names: &names,
            downwards: &downwards,
        };
        let all: Vec<_> = present.iter().copied().collect();
        let found = self.renamed(found, &all, columns.clone(), &renamed).await?;
        let found = match ordering.is_distinct {
            true => self.first_of_equal(found, &own, &columns).await?,
            false => found,
        };
        let left = self.sliced(&found, &own, &downwards, ordering).await?;
        let terms = self.reversed(&names).await?;
        let renamed = Renamed {
            names: &terms,
            downwards: &Slots::new(),
        };
        let columns = left.columns.clone();
        let mut left = self.renamed(left, &own, columns, &renamed).await?;
        left.certain = certain;
        Ok(left)
    }
    /// The places of all terms of some columns.
    pub async fn places(&mut self, bag: &Bag, slots: &Slots) -> io::Result<Rows> {
        let places: Vec<_> = slots.iter().filter_map(|slot| bag.place(*slot)).collect();
        let mut session = RowSession::distinct(&self.env, 1);
        let mut rows = bag.rows.cursor();
        while let Some(block) = rows.next().await? {
            for place in &places {
                for value in block.column(*place) {
                    session.push([value]);
                }
            }
            session.settle().await?;
        }
        let terms = session.finish().await?;
        Box::pin(self.ranks(terms)).await
    }
    /// Solutions with other numbers in some columns, sorted by `last` in the end.
    async fn renamed(
        &self,
        mut bag: Bag,
        slots: &[Slot],
        last: Vec<Slot>,
        renamed: &Renamed<'_>,
    ) -> io::Result<Bag> {
        for (place, slot) in slots.iter().enumerate() {
            bag = bag.sorted(&self.env, &[*slot]).await?;
            let next = slots.get(place + 1).map_or_else(
                || last.clone(),
                |next| Bag::arranged(bag.columns.iter().copied(), |_| true, &[*next]),
            );
            let mut sources = bag.sources(&next);
            for (source, column) in sources.iter_mut().zip(&next) {
                if column == slot {
                    *source = Source::Right(0);
                }
            }
            let mut names = Names::new(renamed.names);
            let mut session = RowSession::new(&self.env, next.len());
            let mut rows = bag.rows.cursor();
            while let Some(block) = rows.next().await? {
                for row in block.rows() {
                    let mut name = names.of(row[0]).await?;
                    if renamed.downwards.contains(slot) {
                        name = u64::MAX - name;
                    }
                    session.push(sources.iter().map(|source| source.of(row, &[name])));
                }
                session.settle().await?;
            }
            bag = Bag::finish(session, next).await?;
        }
        Ok(bag)
    }
    /// The first one of the solutions that have the same in all own columns.
    async fn first_of_equal(&self, bag: Bag, own: &[Slot], last: &[Slot]) -> io::Result<Bag> {
        let first = [&[Slot::Start][..], own].concat();
        let bag = bag.sorted(&self.env, &first).await?;
        let sources = bag.sources(last);
        let mut session = RowSession::new(&self.env, last.len());
        // bounded: one row.
        let mut before: Option<Vec<u64>> = None;
        let mut rows = bag.rows.cursor();
        while let Some(block) = rows.next().await? {
            for (key, group) in block.groups(first.len()) {
                if before.as_deref() != Some(key) {
                    before = Some(key.to_vec());
                    let row = group.rows().next().unwrap_or_default();
                    session.push(sources.iter().map(|source| source.alone(row)));
                }
            }
            session.settle().await?;
        }
        Bag::finish(session, last.to_vec()).await
    }
    /// The solutions that are left of each start, in the order that they have.
    pub async fn sliced(
        &self,
        bag: &Bag,
        own: &[Slot],
        downwards: &Slots,
        ordering: &Ordering<'_>,
    ) -> io::Result<Bag> {
        let mut columns = Vec::with_capacity(own.len() + 2);
        columns.extend(ordering.is_numbered.then_some(Slot::Row));
        columns.push(Slot::Start);
        columns.extend(own);
        let from: Vec<_> = columns
            .iter()
            .map(|slot| (bag.place(*slot), *slot))
            .collect();
        let mut session = RowSession::new(&self.env, columns.len());
        // The start of the last row, how many it had before, and how many are left of all.
        let (mut start, mut before, mut left) = (None, 0, 0);
        let mut rows = bag.rows.cursor();
        while let Some(block) = rows.next().await? {
            for row in block.rows() {
                if start.replace(row[0]) != Some(row[0]) {
                    before = 0;
                }
                if ordering.slice.is_none_or(|slice| slice.has(before)) {
                    session.push(from.iter().map(|(place, slot)| match place {
                        Some(place) if downwards.contains(slot) => u64::MAX - row[*place],
                        Some(place) => row[*place],
                        None => left,
                    }));
                    left += 1;
                }
                before += 1;
            }
            session.settle().await?;
        }
        Bag::finish(session, columns).await
    }
}
/// What stands for the numbers of some columns.
struct Renamed<'n> {
    names: &'n Rows,
    /// Columns that are sorted from the last place to the first.
    downwards: &'n Slots,
}
