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
}
// bounded: by the text of one query, as every list of slots.
pub(super) type Slots = BTreeSet<Slot>;
