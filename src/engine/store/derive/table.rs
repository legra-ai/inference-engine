//! Partial matches of a rule, one after the other in one allocation.
use crate::engine::id::Id;

/// The values of the variables of some matches. A variable that is not known yet has
/// some value of no meaning; the plan of the join says which those are.
#[derive(Clone, Debug)]
pub(super) struct Table {
    /// Variables of the rule.
    width: usize,
    /// Rows, which a rule without variables has too.
    rows: usize,
    // bounded: as many rows as the caller puts in, each of the variables of one rule.
    values: Vec<Id>,
}
impl Table {
    pub const fn new(width: usize) -> Self {
        Self {
            width,
            rows: 0,
            values: Vec::new(),
        }
    }
    pub const fn len(&self) -> usize {
        self.rows
    }
    pub const fn width(&self) -> usize {
        self.width
    }
    pub fn row(&self, row: usize) -> &[Id] {
        &self.values[row * self.width..][..self.width]
    }
    pub fn rows(&self) -> impl Iterator<Item = &[Id]> {
        (0..self.rows).map(|row| self.row(row))
    }
    /// Add a copy of a match, to change.
    pub fn push(&mut self, row: &[Id]) -> &mut [Id] {
        let start = self.values.len();
        self.values.extend_from_slice(row);
        self.rows += 1;
        &mut self.values[start..]
    }
    /// Take the last match out again.
    pub fn pop(&mut self) {
        self.rows -= 1;
        self.values.truncate(self.rows * self.width);
    }
    pub fn clear(&mut self) {
        self.values.clear();
        self.rows = 0;
    }
}
