use serde::Serialize;
use std::fmt;

/// A place in a text. Lines and columns start at one; a column is a character.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Position {
    line: usize,
    column: usize,
}
impl Position {
    /// The first character of a text.
    pub const START: Self = Self { line: 1, column: 1 };

    /// The line, starting at one.
    #[must_use]
    pub const fn line(self) -> usize {
        self.line
    }
    /// The character in its line, starting at one.
    #[must_use]
    pub const fn column(self) -> usize {
        self.column
    }
    pub(super) const fn next_column(self) -> Self {
        Self {
            line: self.line,
            column: self.column + 1,
        }
    }
    pub(super) const fn next_line(self) -> Self {
        Self {
            line: self.line + 1,
            column: 1,
        }
    }
}
impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}, column {}", self.line, self.column)
    }
}
