use super::{
    super::Env,
    rows::{Block, RowSession, Rows},
    slot::{Slot, Slots},
};
use std::{collections::BTreeSet, io, sync::Arc};

/// Solutions of a part of a query, for all starts together. Equal ones are all there.
#[derive(Clone)]
pub(super) struct Bag {
    pub rows: Rows,
    /// What each column has. The rows are sorted by the first one, then by the second one, and
    /// so on. A variable without a value has 0.
    ///
    /// Without [`Slot::Start`], every start has these solutions.
    // bounded: by the text of one query.
    pub columns: Vec<Slot>,
    /// The variables that have a value in every solution. One whose value comes from outside
    /// can be among them without a column.
    pub certain: Slots,
}

/// Where a column of a new row comes from.
#[derive(Clone, Copy, Debug)]
pub(super) enum Source {
    Left(usize),
    Right(usize),
    /// The one that has a value.
    Either(usize, usize),
    Value(u64),
}
impl Source {
    pub fn of(self, left: &[u64], right: &[u64]) -> u64 {
        match self {
            Self::Left(place) => left[place],
            Self::Right(place) => right[place],
            Self::Either(a, b) => left[a].max(right[b]),
            Self::Value(value) => value,
        }
    }
    /// The same without a row on the right.
    pub fn alone(self, left: &[u64]) -> u64 {
        match self {
            Self::Left(place) | Self::Either(place, _) => left[place],
            Self::Right(_) => 0,
            Self::Value(value) => value,
        }
    }
}

impl Bag {
    /// One solution without variables.
    pub async fn one(env: &Arc<Env>) -> io::Result<Self> {
        let mut session = RowSession::new(env, 0);
        session.push([]);
        Self::finish(session, Vec::new()).await
    }
    /// All columns have a value unless something else is said later.
    pub async fn finish(session: RowSession, columns: Vec<Slot>) -> io::Result<Self> {
        Ok(Self {
            rows: session.finish().await?,
            certain: columns.iter().copied().collect(),
            columns,
        })
    }
    pub fn place(&self, slot: Slot) -> Option<usize> {
        self.columns.iter().position(|column| *column == slot)
    }
    pub fn has(&self, slot: Slot) -> bool {
        self.columns.contains(&slot)
    }
    /// Whether this is one solution without variables.
    pub fn is_one(&self) -> bool {
        self.columns.is_empty() && self.rows.count() == 1
    }
    /// Whether some of these variables have a value only in a part of the solutions.
    pub fn is_open(&self, slots: &Slots) -> bool {
        let mut slots = slots.iter();
        slots.any(|slot| self.has(*slot) && !self.certain.contains(slot))
    }
    pub fn slots(&self) -> Slots {
        self.columns.iter().copied().collect()
    }
    /// The wanted ones among some columns, in an order that starts with others.
    pub fn arranged(
        columns: impl IntoIterator<Item = Slot>,
        wanted: impl Fn(Slot) -> bool,
        first: &[Slot],
    ) -> Vec<Slot> {
        let all: Slots = columns.into_iter().filter(|slot| wanted(*slot)).collect();
        let first = first.iter().filter(|slot| all.contains(slot));
        let mut arranged: Vec<_> = first.copied().collect();
        // `Start` is the smallest one.
        for slot in all {
            if !arranged.contains(&slot) {
                arranged.push(slot);
            }
        }
        arranged
    }
    /// The same solutions sorted by some columns.
    pub async fn sorted(&self, env: &Arc<Env>, first: &[Slot]) -> io::Result<Self> {
        if self.columns.starts_with(first) {
            return Ok(self.clone());
        }
        let columns = Self::arranged(self.columns.iter().copied(), |_| true, first);
        let session = RowSession::new(env, columns.len());
        self.copied(session, columns, |_| true).await
    }
    /// Only some columns. Rows that are equal then all stay.
    pub async fn with_columns(self, env: &Arc<Env>, columns: Vec<Slot>) -> io::Result<Self> {
        if columns == self.columns {
            return Ok(self);
        }
        let session = RowSession::new(env, columns.len());
        self.copied(session, columns, |_| true).await
    }
    /// Only some columns, each different row once.
    pub async fn distinct(&self, env: &Arc<Env>, columns: Vec<Slot>) -> io::Result<Self> {
        let session = RowSession::distinct(env, columns.len());
        self.copied(session, columns, |_| true).await
    }
    /// Some of the solutions, with some of the columns.
    pub async fn copied(
        &self,
        mut session: RowSession,
        columns: Vec<Slot>,
        keep: impl Fn(&[u64]) -> bool,
    ) -> io::Result<Self> {
        let sources = self.sources(&columns);
        Box::pin(self.copy_to(&mut session, &sources, keep)).await?;
        let mut bag = Self::finish(session, columns).await?;
        bag.certain.clone_from(&self.certain);
        Ok(bag)
    }
    /// Where the columns are here. One that is not has no value.
    pub fn sources(&self, columns: &[Slot]) -> Vec<Source> {
        let columns = columns.iter().map(|slot| self.place(*slot));
        columns
            .map(|place| place.map_or(Source::Value(0), Source::Left))
            .collect()
    }
    /// Add these solutions to rows with other columns.
    pub async fn copy_to(
        &self,
        session: &mut RowSession,
        sources: &[Source],
        keep: impl Fn(&[u64]) -> bool,
    ) -> io::Result<()> {
        let mut rows = self.rows.cursor();
        while let Some(block) = rows.next().await? {
            for row in block.rows().filter(|row| keep(row)) {
                session.push(sources.iter().map(|source| source.alone(row)));
            }
            session.settle().await?;
        }
        Ok(())
    }
    /// All solutions of some relations.
    pub async fn stacked(env: &Arc<Env>, parts: &[Self]) -> io::Result<Self> {
        // A value from outside that a part has without a column would be missing in its rows.
        let is_left_out = |slot| {
            let mut parts = parts.iter();
            slot == Slot::Row || parts.any(|part| part.certain.contains(&slot) && !part.has(slot))
        };
        let columns = parts.iter().flat_map(|part| part.columns.iter().copied());
        let columns = Self::arranged(columns, |slot| !is_left_out(slot), &[]);
        let mut session = RowSession::new(env, columns.len());
        for part in parts {
            let sources = part.sources(&columns);
            Box::pin(part.copy_to(&mut session, &sources, |_| true)).await?;
        }
        let mut all = Self::finish(session, columns).await?;
        let certain = parts.iter().map(|part| part.certain.clone());
        all.certain = certain.reduce(|all, part| &all & &part).unwrap_or_default();
        Ok(all)
    }
    /// The solutions with their place as the first column.
    pub async fn numbered(&self, env: &Arc<Env>) -> io::Result<Self> {
        let mut columns = vec![Slot::Row];
        columns.extend(&self.columns);
        let mut session = RowSession::new(env, columns.len());
        let mut rows = self.rows.cursor();
        let mut place = 0;
        while let Some(block) = rows.next().await? {
            for row in block.rows() {
                let row = &row[..self.columns.len()];
                session.push([place].into_iter().chain(row.iter().copied()));
                place += 1;
            }
            session.settle().await?;
        }
        let mut bag = Self::finish(session, columns).await?;
        bag.certain.clone_from(&self.certain);
        Ok(bag)
    }
    /// Which of some columns have a value, as the bits of a number, for all solutions.
    // bounded: as many as there are ways to leave out an OPTIONAL of the query.
    pub async fn masks(&self, slots: &[Slot]) -> io::Result<BTreeSet<Mask>> {
        let mut found = BTreeSet::new();
        let places = self.places(slots);
        let mut rows = self.rows.cursor();
        while let Some(block) = rows.next().await? {
            found.extend(block.rows().map(|row| Mask::of(row, &places)));
        }
        Ok(found)
    }
    /// Where these columns are, if they are here.
    pub fn places(&self, slots: &[Slot]) -> Vec<Option<usize>> {
        slots.iter().map(|slot| self.place(*slot)).collect()
    }
}
/// Which of some variables have a value.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Mask(u32);
impl Mask {
    pub fn of(row: &[u64], places: &[Option<usize>]) -> Self {
        let has_value = |place: &Option<usize>| place.is_some_and(|place| row[place] != 0);
        let bits = places.iter().enumerate();
        Self(bits.fold(0, |mask, (bit, place)| {
            mask | u32::from(has_value(place)) << bit
        }))
    }
    pub const fn both(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub const fn has(self, bit: usize) -> bool {
        self.0 >> bit & 1 == 1
    }
}
impl Block<'_> {
    /// The values of a column, neighbours that are equal once.
    pub fn column(self, place: usize) -> impl Iterator<Item = u64> {
        let mut last = None;
        self.rows()
            .map(move |row| row[place])
            .filter(move |value| last.replace(*value) != Some(*value))
    }
}
