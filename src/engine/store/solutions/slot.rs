use std::collections::BTreeSet;

/// What a column of rows is for.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(super) enum Slot {
    /// The place of the start that a solution belongs to.
    Start,
    /// The place of a row among others, while something is found out about it.
    Row,
    /// The value of a variable or blank node of the query, or of a part of an expression.
    /// A name has the same number in the whole query.
    Variable(u16),
    /// What a variable has outside of the query, for a row where the query dropped it.
    Outside(u16),
}
impl Slot {
    /// The column for the value from outside of a variable, beside the one that it has.
    pub const fn outside(self) -> Option<Self> {
        match self {
            Self::Variable(name) => Some(Self::Outside(name)),
            _ => None,
        }
    }
    /// Whether rows keep the column also if nobody reads it later. `before` are those that they
    /// had before a calculation, which can add some for itself.
    pub fn is_left(self, before: &Slots) -> bool {
        match self {
            Self::Start | Self::Row => true,
            Self::Outside(_) => before.contains(&self),
            Self::Variable(_) => false,
        }
    }
}
// bounded: by the text of one query, as every list of slots.
pub(super) type Slots = BTreeSet<Slot>;
