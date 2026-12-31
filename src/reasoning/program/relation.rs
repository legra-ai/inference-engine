//! The relations that rules read and conclude.
use rdf_reasoning::{
    OWL_ONE_CARDINALITY_RELATION, OWL_ZERO_CARDINALITY_RELATION, RDF12_APPEARING_TERM_RELATION,
    RDF12_APPEARING_TRIPLE_RELATION, RDF12_LITERAL_DATATYPE_RELATION, TRIPLE_RELATION,
};

/// The relation of the triples in the base graph, without data blocks and conclusions.
pub const BASE_TRIPLE_RELATION: &str = "urn:inference-engine:sparql-rl:base-triple";

/// The relation of the triples that a rule concludes, if it does not have to read them itself.
/// A rule can then infer something because it is absent.
pub(crate) const CONCLUDED_TRIPLE_RELATION: &str = "urn:inference-engine:concluded-triple";

/// A relation that this crate can supply or store.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum Relation {
    /// Subject, predicate and object of the facts of a graph.
    Triple,
    /// The same for the facts of the input alone, without those of a program and conclusions.
    Input,
    /// A literal and its datatype, for well-typed literals.
    LiteralDatatype,
    /// Each term of a graph, at any depth.
    AppearingTerm,
    /// Each triple of a graph and each triple term, at any depth.
    AppearingTriple,
    /// A triple term, and its subject, predicate and object. No name stands for it: a rule
    /// has a triple term in the place of a term.
    TripleTerm,
    /// The literals with the value 0, as maximum cardinalities.
    ZeroCardinality,
    /// A literal that is the number 1.
    OneCardinality,
    /// What a rule reports about the member of a class. It is never a fact.
    Diagnostic,
    /// What an inconsistency rule says of facts that contradict each other.
    Violation,
    /// One that only the program itself reads, by its place among those of the program. Its
    /// rows are no facts. See [`OwnRelations`](super::OwnRelations).
    Own(usize),
    /// The groups of a `GROUP`, by its place among the same relations: the keys of a group, and
    /// what was calculated for it. Other rules read it as they do facts.
    Group(usize),
    /// The pairs of nodes that a property path connects, by its place among the same relations.
    /// Several rules conclude its rows, and these and others read them as they do facts.
    Path(usize),
}
impl Relation {
    /// The relation with a name of the shared catalogue.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            TRIPLE_RELATION => Some(Self::Triple),
            BASE_TRIPLE_RELATION => Some(Self::Input),
            RDF12_LITERAL_DATATYPE_RELATION => Some(Self::LiteralDatatype),
            RDF12_APPEARING_TERM_RELATION => Some(Self::AppearingTerm),
            RDF12_APPEARING_TRIPLE_RELATION => Some(Self::AppearingTriple),
            OWL_ZERO_CARDINALITY_RELATION => Some(Self::ZeroCardinality),
            OWL_ONE_CARDINALITY_RELATION => Some(Self::OneCardinality),
            _ => None,
        }
    }
    /// Whether a row of the relation is a fact of the graph.
    pub const fn has_facts(self) -> bool {
        matches!(self, Self::Triple | Self::Input)
    }
    /// Whether a row of the relation has this many positions.
    pub const fn has_arity(self, arity: usize) -> bool {
        match self {
            Self::Triple | Self::Input | Self::AppearingTriple => arity == 3,
            Self::TripleTerm => arity == 4,
            Self::LiteralDatatype => arity == 2,
            Self::AppearingTerm
            | Self::ZeroCardinality
            | Self::OneCardinality
            | Self::Diagnostic => arity == 1,
            // Each rule has its own; nothing stores such a row.
            Self::Violation => true,
            // The program says how many it has.
            Self::Own(_) | Self::Group(_) => true,
            Self::Path(_) => arity == 2,
        }
    }
}
