//! Joins of two sorted relations. Neither has to fit in memory, and neither has the rows of
//! one key.
use super::{
    super::Env,
    bag::{Bag, Mask, Source},
    rows::RowSession,
    slot::{Slot, Slots},
};
use std::{io, sync::Arc};

/// What becomes of a solution on the left.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kept {
    /// One for each that fits on the right.
    Matched,
    /// The same, and itself if none fits.
    All,
    /// Itself if none fits.
    Unmatched,
}

/// Two parts of a query whose solutions are combined.
pub(super) struct Join<'j> {
    pub env: &'j Arc<Env>,
    pub left: &'j Bag,
    pub right: &'j Bag,
    /// The variables with a value from outside. Where the start is the same, so is the value.
    pub given: &'j Slots,
    /// Those of them that have to be compared even so.
    pub on: &'j [Slot],
    /// The columns that are needed afterwards, and those that it is sorted by.
    pub wanted: &'j Slots,
    pub first: &'j [Slot],
}
/// The columns that both sides have.
struct Shared {
    /// With a value everywhere.
    certain: Vec<Slot>,
    /// Without a value in some solutions of a side. Those fit every value.
    open: Vec<Slot>,
}
impl Join<'_> {
    fn shared(&self) -> Shared {
        let columns = self.left.columns.iter().copied();
        let both = columns.filter(|slot| self.right.has(*slot));
        let both = both.filter(|slot| !self.given.contains(slot) || self.on.contains(slot));
        let is_certain = |slot: &Slot| {
            let is_place = matches!(slot, Slot::Start | Slot::Row);
            is_place || (self.left.certain.contains(slot) && self.right.certain.contains(slot))
        };
        let (certain, open) = both.partition(is_certain);
        Shared { certain, open }
    }
    /// The columns of the result, and where they come from if both sides are there as given.
    fn columns(&self) -> Vec<Slot> {
        let (left, right) = (self.left, self.right);
        let has_value = |bag: &Bag, slot| bag.has(slot) && bag.certain.contains(&slot);
        let wanted = |slot: Slot| {
            // A value from outside that one side has for certain and the other only in some rows
            // is looked up when it is needed.
            let is_whole = !self.given.contains(&slot)
                || has_value(left, slot)
                || has_value(right, slot)
                || !(left.certain.contains(&slot) || right.certain.contains(&slot));
            is_whole && (matches!(slot, Slot::Start | Slot::Row) || self.wanted.contains(&slot))
        };
        let all = left.columns.iter().chain(&right.columns).copied();
        Bag::arranged(all, wanted, self.first)
    }
    fn sources(columns: &[Slot], left: &Bag, right: &Bag) -> Vec<Source> {
        let columns = columns.iter();
        let sources = columns.map(|slot| match (left.place(*slot), right.place(*slot)) {
            (Some(left), Some(right)) => Source::Either(left, right),
            (Some(left), None) => Source::Left(left),
            (None, Some(right)) => Source::Right(right),
            (None, None) => Source::Value(0),
        });
        sources.collect()
    }
    /// Those that are combined with one of the other side.
    pub async fn inner(&self) -> io::Result<Bag> {
        self.matched(false).await
    }
    /// The same. With `has_common`, only those that have a variable in common, as `MINUS` asks.
    pub async fn matched(&self, has_common: bool) -> io::Result<Bag> {
        let Shared { certain, open } = self.shared();
        let columns = self.columns();
        let mut session = RowSession::new(self.env, columns.len());
        let has_variable = certain.iter().any(|slot| *slot != Slot::Start);
        if open.is_empty() {
            if has_variable || !has_common {
                Box::pin(self.merge(certain, Kept::Matched, &columns, &mut session)).await?;
            }
        } else {
            // Rows with the same variables bound are compared by those that both sides have.
            let rights = self.right.masks(&open).await?;
            for left in self.left.masks(&open).await? {
                let part = self.part(self.left, &open, left).await?;
                for right in &rights {
                    let both = left.both(*right);
                    if has_common && !has_variable && both.is_empty() {
                        continue;
                    }
                    let other = self.part(self.right, &open, *right).await?;
                    let mut keys = certain.clone();
                    let open = open.iter().enumerate();
                    keys.extend(
                        open.filter(|(bit, _)| both.has(*bit))
                            .map(|(_, slot)| *slot),
                    );
                    let join = Join {
                        left: &part,
                        right: &other,
                        ..*self
                    };
                    Box::pin(join.merge(keys, Kept::Matched, &columns, &mut session)).await?;
                }
            }
        }
        let mut bag = Bag::finish(session, columns).await?;
        bag.certain = &self.left.certain | &self.right.certain;
        Ok(bag)
    }
    async fn part(&self, bag: &Bag, open: &[Slot], mask: Mask) -> io::Result<Bag> {
        let places = bag.places(open);
        let session = RowSession::new(self.env, bag.columns.len());
        let keep = |row: &[u64]| Mask::of(row, &places) == mask;
        bag.copied(session, bag.columns.clone(), keep).await
    }
    /// Whether [`Self::or_left`] and [`Self::unmatched`] can tell which rows fit.
    pub fn is_certain(&self) -> bool {
        self.shared().open.is_empty()
    }
    /// All of the left side, combined with those that fit.
    pub async fn or_left(&self) -> io::Result<Bag> {
        let mut bag = self.outer(Kept::All).await?;
        bag.certain.clone_from(&self.left.certain);
        Ok(bag)
    }
    /// Those of the left side that no other fits.
    pub async fn unmatched(&self) -> io::Result<Bag> {
        let mut bag = self.outer(Kept::Unmatched).await?;
        bag.certain.clone_from(&self.left.certain);
        Ok(bag)
    }
    async fn outer(&self, kept: Kept) -> io::Result<Bag> {
        let columns = match kept {
            Kept::Unmatched => {
                let wanted = |slot| matches!(slot, Slot::Start) || self.wanted.contains(&slot);
                Bag::arranged(self.left.columns.iter().copied(), wanted, self.first)
            }
            _ => {
                let mut columns = self.columns();
                // Rows that nothing fits have such a value too.
                let certain = &self.left.certain;
                let is_known = |slot: &Slot| self.given.contains(slot) && certain.contains(slot);
                columns.retain(|slot| self.left.has(*slot) || !is_known(slot));
                columns
            }
        };
        let mut session = RowSession::new(self.env, columns.len());
        let keys = self.shared().certain;
        Box::pin(self.merge(keys, kept, &columns, &mut session)).await?;
        Bag::finish(session, columns).await
    }
    async fn merge(
        &self,
        keys: Vec<Slot>,
        kept: Kept,
        columns: &[Slot],
        session: &mut RowSession,
    ) -> io::Result<()> {
        let keys = self.order(keys);
        let left = self.left.sorted(self.env, &keys).await?;
        let right = self.right.sorted(self.env, &keys).await?;
        let sources = Self::sources(columns, &left, &right);
        let mut rights = right.rows.cursor();
        let mut lefts = left.rows.cursor();
        // bounded: one key.
        let mut last: Option<Vec<u64>> = None;
        while let Some(block) = lefts.next().await? {
            for (key, group) in block.groups(keys.len()) {
                // The rows of a key can go on in the next block.
                match &mut last {
                    Some(last) if last == key => rights.restart(key),
                    Some(last) => last.copy_from_slice(key),
                    None => last = Some(key.to_vec()),
                }
                let mut is_matched = false;
                while let Some(found) = rights.seek(key).await? {
                    let count = found.starting_with(key);
                    let is_end = count < found.len();
                    is_matched |= count > 0;
                    if count == 0 || kept == Kept::Unmatched {
                        break;
                    }
                    for right in found.first(count).rows() {
                        for left in group.rows() {
                            session.push(sources.iter().map(|source| source.of(left, right)));
                        }
                        session.settle().await?;
                    }
                    rights.consume(count);
                    if is_end {
                        break;
                    }
                }
                if !is_matched && kept != Kept::Matched {
                    for left in group.rows() {
                        session.push(sources.iter().map(|source| source.alone(left)));
                    }
                }
            }
            session.settle().await?;
        }
        Ok(())
    }
    /// The order that saves sorting a side, if there is one.
    fn order(&self, keys: Vec<Slot>) -> Vec<Slot> {
        for bag in [self.left, self.right] {
            if let Some(first) = bag.columns.get(..keys.len())
                && first.iter().all(|slot| keys.contains(slot))
            {
                return first.to_vec();
            }
        }
        keys
    }
}
