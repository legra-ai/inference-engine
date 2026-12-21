//! The relations that rules read and conclude.
use rdf_reasoning::{
    RDF12_APPEARING_TERM_RELATION, RDF12_APPEARING_TRIPLE_RELATION,
    RDF12_LITERAL_DATATYPE_RELATION, TRIPLE_RELATION,
};

/// A relation that this crate can supply or store.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Relation {
    /// Subject, predicate and object of the facts of a graph.
    Triple,
    /// A literal and its datatype, for well-typed literals.
    LiteralDatatype,
    /// Each term of a graph, at any depth.
    AppearingTerm,
    /// Each triple of a graph and each triple term, at any depth.
    AppearingTriple,
    /// What a rule reports about the member of a class. It is never a fact.
    Diagnostic,
}
impl Relation {
    /// The relation with a name of the shared catalogue.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            TRIPLE_RELATION => Some(Self::Triple),
            RDF12_LITERAL_DATATYPE_RELATION => Some(Self::LiteralDatatype),
            RDF12_APPEARING_TERM_RELATION => Some(Self::AppearingTerm),
            RDF12_APPEARING_TRIPLE_RELATION => Some(Self::AppearingTriple),
            _ => None,
        }
    }
    pub const fn arity(self) -> usize {
        match self {
            Self::Triple | Self::AppearingTriple => 3,
            Self::LiteralDatatype => 2,
            Self::AppearingTerm | Self::Diagnostic => 1,
        }
    }
}
