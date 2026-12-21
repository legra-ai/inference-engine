//! Row indexes that catch up with the log of rows in sorted runs.
use super::{
    log::Log,
    row::{Order, Position, RowKey},
};
use redb::{ReadableTable, Table, TableDefinition, WriteTransaction};
use std::{
    collections::HashSet,
    hash::{BuildHasher, RandomState},
    io,
};

/// Rows sorted in memory before they are added to an index. Neighbouring rows
/// then change the same page, and a page is read and written once for all.
pub(super) const SORTED_ROWS: usize = if cfg!(test) { 100 } else { 256 * 1024 };

/// One key order of the rows, up to some position.
pub(super) struct Index<'t> {
    order: Order,
    table: Table<'t, RowKey, Position>,
    end: Position,
}
impl<'t> Index<'t> {
    /// Open the index, which has every row between its first one and `end`.
    pub fn open(
        transaction: &'t WriteTransaction,
        name: TableDefinition<'static, RowKey, Position>,
        order: Order,
        end: Position,
    ) -> io::Result<Self> {
        let table = transaction.open_table(name).map_err(io::Error::other)?;
        Ok(Self { order, table, end })
    }
    pub const fn order(&self) -> Order {
        self.order
    }
    pub const fn end(&self) -> Position {
        self.end
    }
    pub const fn table(&self) -> &Table<'t, RowKey, Position> {
        &self.table
    }
    pub fn into_table(self) -> Table<'t, RowKey, Position> {
        self.table
    }
    pub fn contains(&self, row: RowKey) -> io::Result<bool> {
        Ok(self.table.get(row).map_err(io::Error::other)?.is_some())
    }
    /// Add the rows of the log from the end of the index to `end`.
    pub fn extend(&mut self, log: &Log<'_>, end: Position) -> io::Result<()> {
        if self.end >= end {
            return Ok(());
        }
        let mut rows = log.read(self.end..end)?;
        // bounded: SORTED_ROWS fixed-size rows.
        let mut sorted = Vec::new();
        loop {
            while sorted.len() < SORTED_ROWS {
                let Some((row, at)) = rows.next()? else {
                    break;
                };
                sorted.push((row.reordered(Order::Spo, self.order), at));
            }
            if sorted.is_empty() {
                break;
            }
            sorted.sort_unstable();
            for (row, at) in sorted.drain(..) {
                self.table.insert(row, at).map_err(io::Error::other)?;
            }
        }
        self.end = end;
        Ok(())
    }
}

/// Answers most questions about rows that are absent without reading an index.
///
/// Reasoning offers each new row once and asks for it before. A bit filter of a
/// fixed size says that a row is certainly new. With very many rows it says so
/// less often, which costs time but never changes an answer.
pub(super) struct Recent {
    // bounded: SORTED_ROWS rows that the `spo` index does not have yet.
    rows: HashSet<RowKey, RandomState>,
    // bounded: FILTER_WORDS words.
    filter: Box<[u64]>,
}
/// 8 MiB. One row in ten is looked up needlessly at about fourteen million rows.
const FILTER_WORDS: usize = 1024 * 1024;

/// What is known about a row without reading an index.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Known {
    Absent,
    Present,
    /// Only the index can tell.
    Unknown,
}
impl Recent {
    pub fn new() -> Self {
        Self {
            rows: HashSet::default(),
            filter: vec![0; FILTER_WORDS].into_boxed_slice(),
        }
    }
    /// A word of the filter, and four of its bits.
    fn place(&self, row: &RowKey) -> (usize, u64) {
        let hash = self.rows.hasher().hash_one(row);
        let word = (hash >> 32) as usize % FILTER_WORDS;
        let bits = [0, 6, 12, 18].map(|shift| 1 << ((hash >> shift) & 63));
        (word, bits.into_iter().fold(0, |all, bit: u64| all | bit))
    }
    pub fn find(&self, row: &RowKey) -> Known {
        let (word, bits) = self.place(row);
        if self.filter[word] & bits != bits {
            Known::Absent
        } else if self.rows.contains(row) {
            Known::Present
        } else {
            Known::Unknown
        }
    }
    pub fn add(&mut self, row: RowKey) {
        let (word, bits) = self.place(&row);
        self.filter[word] |= bits;
        self.rows.insert(row);
    }
    pub fn is_full(&self) -> bool {
        self.rows.len() >= SORTED_ROWS
    }
    /// The `spo` index now has every row.
    pub fn indexed(&mut self) {
        self.rows.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::id::{GraphId, Id};

    #[test]
    fn an_absent_row_is_never_called_present_and_a_stored_one_never_absent() {
        let row = |number: u8| {
            let id = Id::from_bytes([0, 0, 0, number, 0]);
            RowKey::new(Order::Spo, GraphId::DEFAULT, [id, Id::MIN, id])
        };
        let mut recent = Recent::new();
        for number in 0..100 {
            assert_ne!(recent.find(&row(number)), Known::Present);
            recent.add(row(number));
            assert_eq!(recent.find(&row(number)), Known::Present);
        }
        assert!(recent.is_full());
        recent.indexed();
        assert!(!recent.is_full());
        for number in 0..100 {
            assert_eq!(recent.find(&row(number)), Known::Unknown);
        }
    }
}
