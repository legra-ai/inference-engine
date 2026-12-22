use super::{PathPattern, Position, TriplePattern};

/// Where triples stand, which decides what can be in them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TriplesForm {
    /// No variables and no paths.
    Data,
    /// Variables but no paths.
    Template,
    /// Variables and paths.
    Pattern,
}

/// One triple or path of a block, with the shorthand forms written out: predicate
/// and object lists, collections, blank node property lists, reifiers and annotations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TriplesStatement {
    /// Where the predicate stands, or the shorthand form it comes from.
    pub position: Position,
    /// The triple or path.
    pub item: TriplesItem,
}

/// What a block of triples consists of.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TriplesItem {
    /// A triple, or a pattern or template for one.
    Triple(TriplePattern),
    /// A path that is more than one predicate.
    Path(PathPattern),
}
