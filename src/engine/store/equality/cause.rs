//! Why two terms are equal, as a number that can be sorted.
use crate::engine::id::Id;

/// The property or list that made terms equal, and which of the two it is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Cause(u64);
/// What the term of a [`Cause`] is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CauseKind {
    /// A functional or inverse functional property, or any before this is known.
    Property,
    /// A property of which a restriction allows one value.
    OneValue,
    /// The list of a key.
    Key,
}
impl Cause {
    // Identifiers have 40 bits.
    const ONE_VALUE: u64 = 1 << 62;
    const KEY: u64 = 1 << 63;

    pub const fn new(kind: CauseKind, term: Id) -> Self {
        let tag = match kind {
            CauseKind::Property => 0,
            CauseKind::OneValue => Self::ONE_VALUE,
            CauseKind::Key => Self::KEY,
        };
        Self(term.number() | tag)
    }
    pub const fn from_number(number: u64) -> Self {
        Self(number)
    }
    pub const fn number(self) -> u64 {
        self.0
    }
    pub const fn kind(self) -> CauseKind {
        if self.0 & Self::KEY != 0 {
            CauseKind::Key
        } else if self.0 & Self::ONE_VALUE != 0 {
            CauseKind::OneValue
        } else {
            CauseKind::Property
        }
    }
    pub fn term(self) -> Id {
        Id::from_number(self.0 & !(Self::KEY | Self::ONE_VALUE))
    }
}
