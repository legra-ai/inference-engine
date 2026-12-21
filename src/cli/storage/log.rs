//! Every row in the order of insertion.
use super::row::{Position, ROW_BYTES, RowKey};
use redb::{Range as Entries, ReadableTable, Table, TableDefinition, WriteTransaction};
use std::{io, ops::Range};

/// Rows stored as one database entry, so that adding a row is mostly a copy.
const ENTRY_ROWS: u64 = 64;
const ROWS: TableDefinition<u64, &[u8]> = TableDefinition::new("rows");

/// Appends rows, and reads them again from any position.
pub(super) struct Log<'t> {
    entries: Table<'t, u64, &'static [u8]>,
    last: Entry,
}
/// The rows after the last complete entry.
// bounded: ENTRY_ROWS rows.
#[derive(Default)]
pub(super) struct Entry(Vec<u8>);

impl<'t> Log<'t> {
    /// Continue the log of an earlier transaction, which ended with `last`.
    pub fn open(transaction: &'t WriteTransaction, last: Entry) -> io::Result<Self> {
        let entries = transaction.open_table(ROWS).map_err(io::Error::other)?;
        Ok(Self { entries, last })
    }
    pub fn close(self) -> Entry {
        self.last
    }
    /// Store the row at `at`, the position after the last one.
    pub fn append(&mut self, at: Position, row: RowKey) -> io::Result<()> {
        self.last.0.extend_from_slice(row.bytes());
        if (at.number() + 1).is_multiple_of(ENTRY_ROWS) {
            self.entries
                .insert(at.number() / ENTRY_ROWS, self.last.0.as_slice())
                .map_err(io::Error::other)?;
            self.last.0.clear();
        }
        Ok(())
    }
    pub fn read(&self, positions: Range<Position>) -> io::Result<Rows<'_>> {
        let first = positions.start.number() / ENTRY_ROWS;
        let entries = self.entries.range(first..).map_err(io::Error::other)?;
        Ok(Rows {
            entries,
            last: Some(&self.last),
            entry: Vec::new(),
            next: first * ENTRY_ROWS,
            positions: positions.start.number()..positions.end.number(),
        })
    }
}

/// Rows of consecutive positions.
pub(super) struct Rows<'l> {
    entries: Entries<'l, u64, &'static [u8]>,
    last: Option<&'l Entry>,
    // bounded: ENTRY_ROWS rows, in reverse.
    entry: Vec<RowKey>,
    /// Position of the last element of `entry`.
    next: u64,
    positions: Range<u64>,
}
impl Rows<'_> {
    fn load(&mut self) -> io::Result<bool> {
        let stored = self.entries.next().transpose().map_err(io::Error::other)?;
        let rows = match &stored {
            Some((_, rows)) => rows.value(),
            None => match self.last.take() {
                Some(Entry(rows)) => rows.as_slice(),
                None => return Ok(false),
            },
        };
        let (rows, _) = rows.as_chunks::<ROW_BYTES>();
        self.entry.extend(rows.iter().rev().map(RowKey::from_array));
        Ok(true)
    }
    pub fn next(&mut self) -> io::Result<Option<(RowKey, Position)>> {
        while self.next < self.positions.end {
            let Some(row) = self.entry.pop() else {
                if self.load()? {
                    continue;
                }
                return Ok(None);
            };
            let at = self.next;
            self.next += 1;
            if at >= self.positions.start {
                return Ok(Some((row, Position::from_number(at))));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{
        id::{GraphId, Id},
        storage::row::Order,
    };
    use redb::{Database, backends::InMemoryBackend};

    fn row(number: u64) -> RowKey {
        let [_, _, _, bytes @ ..] = number.to_be_bytes();
        RowKey::new(Order::Spo, GraphId::DEFAULT, [Id::from_bytes(bytes); 3])
    }

    #[test]
    fn rows_read_back_from_any_position_and_across_transactions() {
        let database = Database::builder()
            .create_with_backend(InMemoryBackend::new())
            .unwrap();
        let mut last = Entry::default();
        for range in [0..70, 70..128, 128..300] {
            let transaction = database.begin_write().unwrap();
            let mut log = Log::open(&transaction, last).unwrap();
            for at in range.clone() {
                log.append(Position::from_number(at), row(at)).unwrap();
            }
            for start in [0, 1, 63, 64, 65, range.end - 1, range.end] {
                for end in [start, start + 1, range.end] {
                    let positions = Position::from_number(start)..Position::from_number(end);
                    let mut rows = log.read(positions).unwrap();
                    for at in start..end.min(range.end) {
                        let expected = (row(at), Position::from_number(at));
                        assert_eq!(rows.next().unwrap(), Some(expected));
                    }
                    assert_eq!(rows.next().unwrap(), None);
                }
            }
            last = log.close();
            transaction.commit().unwrap();
        }
    }
}
