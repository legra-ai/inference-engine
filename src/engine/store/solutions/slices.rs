//! Which solutions of each start `OFFSET` and `LIMIT` leave.
use super::{
    bag::Bag,
    evaluation::Evaluation,
    order::Ordering,
    rows::RowSession,
    slot::{Slot, Slots},
};
use std::io;

impl Evaluation {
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
    /// The solutions of the starts that have at most so many, and those of the others.
    pub async fn split(&self, bag: &Bag, limit: u64) -> io::Result<(Bag, Bag)> {
        let bag = bag.sorted(&self.env, &[Slot::Start]).await?;
        let mut crowded = RowSession::new(&self.env, 1);
        let (mut start, mut before) = (None, 0);
        let mut rows = bag.rows.cursor();
        while let Some(block) = rows.next().await? {
            for row in block.rows() {
                if start.replace(row[0]) != Some(row[0]) {
                    before = 0;
                }
                if before == limit {
                    crowded.push([row[0]]);
                }
                before += 1;
            }
            crowded.settle().await?;
        }
        let crowded = crowded.finish().await?;
        let mut few = RowSession::new(&self.env, bag.columns.len());
        let mut many = RowSession::new(&self.env, bag.columns.len());
        let mut crowded = crowded.cursor();
        // The next start with too many, once it is looked up.
        let (mut start, mut is_crowded) = (None, false);
        let mut rows = bag.rows.cursor();
        while let Some(block) = rows.next().await? {
            for row in block.rows() {
                if start.replace(row[0]) != Some(row[0]) {
                    let next = crowded.seek(&row[..1]).await?;
                    let next = next.and_then(|block| block.rows().next().map(|next| next[0]));
                    is_crowded = next == Some(row[0]);
                }
                let session = if is_crowded { &mut many } else { &mut few };
                session.push(row[..bag.columns.len()].iter().copied());
            }
            few.settle().await?;
            many.settle().await?;
        }
        let mut few = Bag::finish(few, bag.columns.clone()).await?;
        let mut many = Bag::finish(many, bag.columns).await?;
        few.certain.clone_from(&bag.certain);
        many.certain = bag.certain;
        Ok((few, many))
    }
}
