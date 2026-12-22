//! What the checks of datatypes and of equality found, in terms of scratch storage.
use super::id::{GraphId, Id};
use rdf_reasoning::RdfMappedDatatypeSet;

/// The kinds of finding, in the order in which they are listed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FindingKind {
    IllTypedLiteral,
    LiteralOutsideDatatype,
    DatatypeAsValue,
    FalseDatatypeInclusion,
    EmptyValueIntersection,
    /// Two terms are equal, and stated to be different.
    EqualButStatedDifferent,
    EqualLiteralsWithDifferentValues,
    /// Two terms are equal, and RDF gives each a meaning of its own.
    EqualTermsWithFixedMeanings,
    /// Terms contradict each other, and are too many to find out which.
    TooManyContradictingTerms,
    UncheckedLiteral,
}
impl FindingKind {
    pub const ALL: [Self; 10] = [
        Self::IllTypedLiteral,
        Self::LiteralOutsideDatatype,
        Self::DatatypeAsValue,
        Self::FalseDatatypeInclusion,
        Self::EmptyValueIntersection,
        Self::EqualButStatedDifferent,
        Self::EqualLiteralsWithDifferentValues,
        Self::EqualTermsWithFixedMeanings,
        Self::TooManyContradictingTerms,
        Self::UncheckedLiteral,
    ];
    /// What the summary counts.
    pub const fn counted(self) -> &'static str {
        match self {
            Self::IllTypedLiteral => "literals without a valid lexical form",
            Self::LiteralOutsideDatatype => "literals outside a datatype required of them",
            Self::DatatypeAsValue => "datatypes used as a literal value",
            Self::FalseDatatypeInclusion => "false subclass statements between datatypes",
            Self::EmptyValueIntersection => "resources in datatypes without a common value",
            Self::EqualButStatedDifferent => "equalities of terms stated to be different",
            Self::EqualLiteralsWithDifferentValues => {
                "equalities of literals with different values"
            }
            Self::EqualTermsWithFixedMeanings => {
                "equalities of terms with a fixed meaning of their own"
            }
            Self::TooManyContradictingTerms => {
                "sets of equal terms with a contradiction and too many terms to resolve it"
            }
            Self::UncheckedLiteral => "literals too large to check",
        }
    }
}

/// One distinct finding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Finding {
    pub graph: GraphId,
    pub kind: FindingKind,
    /// The triple that shows the problem, if one does.
    pub statement: Option<[Id; 3]>,
    /// The literal or resource with the problem.
    pub member: Id,
    /// The datatypes that conflict with it.
    pub datatypes: RdfMappedDatatypeSet,
}

/// Distinct findings per kind.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct FindingCounts([u64; FindingKind::ALL.len()]);
impl FindingCounts {
    pub fn add(&mut self, kind: FindingKind) {
        self.0[kind as usize] += 1;
    }
    pub fn total(&self) -> u64 {
        self.0.iter().sum()
    }
    /// Kinds that occur, with their counts.
    pub fn iter(&self) -> impl Iterator<Item = (FindingKind, u64)> {
        FindingKind::ALL
            .into_iter()
            .zip(self.0)
            .filter(|(_, count)| *count > 0)
    }
}
