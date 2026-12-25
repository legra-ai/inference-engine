//! What a caller gets to know about a problem.
use crate::engine::{finding::FindingKind as ProblemKind, unused::UnusedReason};
use rdf_reasoning::RdfMappedDatatypeSet;
use rdf_structural_model::{GraphName, Term, Triple};

/// Something that a run found, about one place in the data.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Finding {
    /// What kind of finding this is.
    pub kind: FindingKind,
    /// One or two sentences about it.
    pub message: String,
    /// What the message is made of, besides the terms.
    pub details: FindingDetails,
    /// The term that the finding is about.
    pub focus: Term,
    /// The property that leads from the focus to the value.
    pub path: Option<iri_rfc3987::Iri<String>>,
    /// The value with the problem, or the term of OWL that has no effect.
    pub value: Option<Term>,
    /// The class, property, restriction or assertion that the statement contradicts.
    pub contradicts: Option<Term>,
    /// The statement that shows the problem. `None` if there is none, or if it is no RDF, as
    /// one that rules derived about a literal.
    pub statement: Option<FoundStatement>,
    /// The graph that was checked.
    pub graph: GraphName,
}

/// A statement that shows a problem.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct FoundStatement {
    /// The statement itself.
    pub triple: Triple,
    /// Whether the graph has it in the input, with these terms. Otherwise it was derived, and
    /// no source says it in these words.
    pub is_stated: bool,
}

/// The kinds of finding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FindingKind {
    /// The data is wrong, or something could not be checked.
    Problem(ProblemKind),
    /// Statements with a term of OWL that the selected rules do not use.
    WithoutEffect,
}
impl FindingKind {
    /// The IRI of the kind, in the EKGF Data Quality Ontology or in SHACL.
    #[must_use]
    pub const fn iri(self) -> &'static str {
        match self {
            Self::Problem(kind) => kind.iri(),
            Self::WithoutEffect => "https://ekgf.org/ontology/data-quality#StatementWithoutEffect",
        }
    }
    /// A short name for people.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Problem(kind) => kind.title(),
            Self::WithoutEffect => "Statement without effect",
        }
    }
    /// How serious it is.
    #[must_use]
    pub const fn severity(self) -> Severity {
        match self {
            Self::Problem(kind) if kind.is_violation() => Severity::Violation,
            Self::Problem(_) => Severity::Warning,
            Self::WithoutEffect => Severity::Information,
        }
    }
}

/// How serious a finding is.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Severity {
    /// Nothing is wrong.
    Information,
    /// Something could not be checked.
    Warning,
    /// The data is wrong.
    Violation,
}

/// What the message of a finding is made of, as values.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum FindingDetails {
    /// Nothing but the terms.
    None,
    /// The datatypes that conflict with the value.
    Datatypes(RdfMappedDatatypeSet),
    /// Statements that the selected rules do not use.
    WithoutEffect {
        /// How many there are in the graph, with this term and for this reason.
        statements: u64,
        /// Why the rules do not use them.
        reason: UnusedReason,
    },
}
