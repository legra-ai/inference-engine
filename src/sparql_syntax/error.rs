use super::{Position, SyntaxErrorReason};
use serde::Serialize;
use std::{error::Error, fmt};

/// Why and where a text could not be read.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SyntaxError {
    position: Position,
    reason: SyntaxErrorReason,
}
impl SyntaxError {
    pub(crate) const fn new(position: Position, reason: SyntaxErrorReason) -> Self {
        Self { position, reason }
    }
    /// Where the part starts that is wrong.
    #[must_use]
    pub const fn position(&self) -> Position {
        self.position
    }
    /// What is wrong with it.
    #[must_use]
    pub const fn reason(&self) -> &SyntaxErrorReason {
        &self.reason
    }
}
impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.position, self.reason)
    }
}
impl Error for SyntaxError {}
