//! Rows that are read by their places.
use crate::engine::store::Env;
use sort_governor::{ColumnCursor, ColumnRow};
use std::io;

/// The rows of a question by their places, which only go up.
pub(super) struct Places<const N: usize>
where
    [u64; N]: ColumnRow<N>,
{
    rows: ColumnCursor<[u64; N], N, Env>,
    // bounded: one block of rows.
    block: Vec<[u64; N]>,
    /// The place of the first row of the block.
    first: u64,
}
impl<const N: usize> Places<N>
where
    [u64; N]: ColumnRow<N>,
{
    pub const fn new(rows: ColumnCursor<[u64; N], N, Env>) -> Self {
        Self {
            rows,
            block: Vec::new(),
            first: 0,
        }
    }
    pub async fn at(&mut self, place: u64) -> io::Result<Option<[u64; N]>> {
        loop {
            if let Some(row) = self.block.get((place - self.first) as usize) {
                return Ok(Some(*row));
            }
            self.first += self.block.len() as u64;
            self.block.clear();
            match self.rows.next().await? {
                Some(rows) => self.block.extend(rows),
                None => return Ok(None),
            }
        }
    }
}
