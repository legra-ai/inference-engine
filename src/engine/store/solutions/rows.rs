//! Rows whose number of columns is known only when a query runs.
//!
//! They are stored in one of a few widths. The columns that are left over are 0, which takes next
//! to no space once a run is compressed.
use super::super::Env;
use crate::engine::work::Pace;
use sort_governor::{ColumnCursor, ColumnRun, ColumnSession};
use std::{io, slice::ChunksExact, sync::Arc};

/// The most columns that rows can have.
pub(super) const WIDEST: usize = 32;
/// Values that are collected before they are sorted.
const TOGETHER: usize = 32 * 1024;

macro_rules! each_width {
    ($value:expr, $kind:ident, $rows:ident => $body:expr) => {
        match $value {
            $kind::Four($rows) => $body,
            $kind::Eight($rows) => $body,
            $kind::Sixteen($rows) => $body,
            $kind::ThirtyTwo($rows) => $body,
        }
    };
}

/// Sorted rows, equal ones among them.
#[derive(Clone)]
pub(super) enum Rows {
    Four(ColumnRun<[u64; 4], 4, Env>),
    Eight(ColumnRun<[u64; 8], 8, Env>),
    Sixteen(ColumnRun<[u64; 16], 16, Env>),
    ThirtyTwo(ColumnRun<[u64; 32], 32, Env>),
}
enum Session {
    Four(ColumnSession<[u64; 4], 4, Env>),
    Eight(ColumnSession<[u64; 8], 8, Env>),
    Sixteen(ColumnSession<[u64; 16], 16, Env>),
    ThirtyTwo(ColumnSession<[u64; 32], 32, Env>),
}
enum Cursor {
    Four(ColumnCursor<[u64; 4], 4, Env>),
    Eight(ColumnCursor<[u64; 8], 8, Env>),
    Sixteen(Box<ColumnCursor<[u64; 16], 16, Env>>),
    ThirtyTwo(Box<ColumnCursor<[u64; 32], 32, Env>>),
}
impl Rows {
    pub fn count(&self) -> u64 {
        each_width!(self, Self, rows => rows.rows())
    }
    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }
    pub fn cursor(&self) -> RowCursor {
        let (cursor, width) = match self {
            Self::Four(rows) => (Cursor::Four(rows.cursor()), 4),
            Self::Eight(rows) => (Cursor::Eight(rows.cursor()), 8),
            Self::Sixteen(rows) => (Cursor::Sixteen(Box::new(rows.cursor())), 16),
            Self::ThirtyTwo(rows) => (Cursor::ThirtyTwo(Box::new(rows.cursor())), 32),
        };
        RowCursor {
            cursor,
            width,
            pace: Pace::new(None),
        }
    }
}

/// Sorts rows.
pub(super) struct RowSession {
    session: Session,
    width: usize,
    // bounded: `TOGETHER` values and one row.
    waiting: Vec<u64>,
    pace: Pace,
}
impl RowSession {
    /// Equal rows all stay.
    pub fn new(env: &Arc<Env>, columns: usize) -> Self {
        let (session, width) = match columns {
            0..=4 => (Session::Four(env.sort_all()), 4),
            5..=8 => (Session::Eight(env.sort_all()), 8),
            9..=16 => (Session::Sixteen(env.sort_all()), 16),
            _ => (Session::ThirtyTwo(env.sort_all()), 32),
        };
        assert!(columns <= width, "a plan has no wider rows");
        Self {
            session,
            width,
            waiting: Vec::new(),
            pace: Pace::new(Some(env.work.clone())),
        }
    }
    /// Only one of equal rows stays.
    pub fn distinct(env: &Arc<Env>, columns: usize) -> Self {
        let all = Self::new(env, columns);
        let session = match all.session {
            Session::Four(rows) => Session::Four(rows.distinct()),
            Session::Eight(rows) => Session::Eight(rows.distinct()),
            Session::Sixteen(rows) => Session::Sixteen(rows.distinct()),
            Session::ThirtyTwo(rows) => Session::ThirtyTwo(rows.distinct()),
        };
        Self { session, ..all }
    }
    /// Add a row. [`Self::settle`] has to follow now and then.
    pub fn push(&mut self, row: impl IntoIterator<Item = u64>) {
        let end = self.waiting.len() + self.width;
        self.waiting.extend(row);
        debug_assert!(self.waiting.len() <= end, "a row has too many columns");
        self.waiting.resize(end, 0);
    }
    /// Sort the added rows, if there are many.
    pub async fn settle(&mut self) -> io::Result<()> {
        if self.waiting.len() >= TOGETHER {
            self.sort().await?;
        }
        Ok(())
    }
    async fn sort(&mut self) -> io::Result<()> {
        let rows = self.waiting.len() / self.width;
        self.pace.rows(rows as u64).await?;
        each_width!(&mut self.session, Session, session => {
            session.extend(self.waiting.as_chunks().0).await?;
        });
        self.waiting.clear();
        Ok(())
    }
    pub async fn finish(mut self) -> io::Result<Rows> {
        self.sort().await?;
        self.pace.end()?;
        Ok(match self.session {
            Session::Four(session) => Rows::Four(session.finish().await?),
            Session::Eight(session) => Rows::Eight(session.finish().await?),
            Session::Sixteen(session) => Rows::Sixteen(session.finish().await?),
            Session::ThirtyTwo(session) => Rows::ThirtyTwo(session.finish().await?),
        })
    }
}

/// Some rows that follow each other.
#[derive(Clone, Copy)]
pub(super) struct Block<'a> {
    values: &'a [u64],
    width: usize,
}
impl<'a> Block<'a> {
    pub const fn len(self) -> usize {
        self.values.len() / self.width
    }
    pub fn rows(self) -> ChunksExact<'a, u64> {
        self.values.chunks_exact(self.width)
    }
    /// At most this many rows at a time.
    pub fn parts(self, rows: usize) -> impl Iterator<Item = Self> {
        let parts = self.values.chunks(rows * self.width);
        parts.map(move |values| Self { values, ..self })
    }
    /// How many of the first rows start with these values.
    pub fn starting_with(self, key: &[u64]) -> usize {
        let (rows, _) = (self.len(), ());
        let is_same = |row: usize| self.values[row * self.width..][..key.len()] == *key;
        // Most groups are small.
        let near = (0..rows.min(4)).take_while(|row| is_same(*row)).count();
        if near < 4 {
            return near;
        }
        let (mut same, mut other) = (near, rows);
        while same < other {
            let middle = usize::midpoint(same, other);
            if is_same(middle) {
                same = middle + 1;
            } else {
                other = middle;
            }
        }
        same
    }
    pub fn first(self, rows: usize) -> Self {
        Self {
            values: &self.values[..rows * self.width],
            ..self
        }
    }
    /// Those with the same first columns together.
    pub fn groups(self, key: usize) -> impl Iterator<Item = (&'a [u64], Self)> {
        let mut rest = self;
        std::iter::from_fn(move || {
            let first = rest.values.get(..key.min(rest.values.len()))?;
            if rest.values.is_empty() {
                return None;
            }
            let count = rest.starting_with(first);
            let group = rest.first(count);
            rest.values = &rest.values[count * rest.width..];
            Some((first, group))
        })
    }
}

/// Reads sorted rows.
pub(super) struct RowCursor {
    cursor: Cursor,
    width: usize,
    pace: Pace,
}
impl RowCursor {
    /// The next rows, which are then passed. `None` at the end.
    pub async fn next(&mut self) -> io::Result<Option<Block<'_>>> {
        let width = self.width;
        let values = each_width!(&mut self.cursor, Cursor, cursor => {
            cursor.next().await?.map(<[_]>::as_flattened)
        });
        let block = values.map(|values| Block { values, width });
        // Whoever reads them can leave all of them out, and then sorts none.
        self.pace.passed(block.map_or(0, Block::len) as u64).await?;
        Ok(block)
    }
    /// Move forward to the first row that does not come before these values, and look at the
    /// rows from there. They are not passed.
    pub async fn seek(&mut self, key: &[u64]) -> io::Result<Option<Block<'_>>> {
        let width = self.width;
        let values = each_width!(&mut self.cursor, Cursor, cursor => {
            cursor.seek(&Self::start(key)).await?.map(<[_]>::as_flattened)
        });
        Ok(values.map(|values| Block { values, width }))
    }
    pub fn consume(&mut self, rows: usize) {
        each_width!(&mut self.cursor, Cursor, cursor => cursor.consume(rows));
    }
    /// Go to the first row with these values, forward or back.
    pub fn restart(&mut self, key: &[u64]) {
        each_width!(&mut self.cursor, Cursor, cursor => cursor.restart(Self::start(key)..));
    }
    fn start<const N: usize>(key: &[u64]) -> [u64; N] {
        let mut row = [0; N];
        row[..key.len()].copy_from_slice(key);
        row
    }
}
