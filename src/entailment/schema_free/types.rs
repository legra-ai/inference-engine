use crate::{
    entailment::{EntailmentError, EntailmentLimits},
    reasoning::{LiteralRole, OccurrenceError, OccurrenceLimits, TermOccurrence},
};
use rdf_reasoning::Rdf12Datatype;
use serde::{Deserialize, Serialize};
use std::{error::Error, fmt, num::NonZeroU32};

/// Explicit admission, matching and per-IRI metadata budgets; no defaults.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchemaFreeLimits {
    pub(super) traversal: OccurrenceLimits,
    pub(super) matching: EntailmentLimits,
    pub(super) iri_bytes: NonZeroU32,
}
impl SchemaFreeLimits {
    /// Bound each source/target admission traversal and the complete matcher.
    /// IRI reads and blank checks occur at most once per admitted appearance.
    pub const fn new(
        traversal: OccurrenceLimits,
        matching: EntailmentLimits,
        iri_bytes: NonZeroU32,
    ) -> Self {
        Self {
            traversal,
            matching,
            iri_bytes,
        }
    }
}

/// Completed work for a decision within the checked schema-free-source fragment.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchemaFreeReport {
    /// Fully examined source appearances, including recursive/repeated paths.
    pub source_occurrences: u64,
    /// Fully examined target appearances, including recursive/repeated paths.
    pub target_occurrences: u64,
    /// Ordinary-predicate patterns retained; zero when matching was not invoked.
    pub projected_target_triples: u32,
    /// Shared matcher's bounded work; zero when a completed certificate avoids it.
    pub matching_steps: u64,
}

/// A condition outside this proven fragment, not a non-entailment witness.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SchemaFreeRestriction {
    /// An IRI in the RDF, RDFS or XSD namespace appears in the source.
    ReservedSourceVocabulary,
    /// A literal appears in either graph; no lexical payload was inspected.
    Literal,
    /// Ordinary constraints matched, but a standard-predicate constraint remains unproved.
    UnresolvedStandardConstraint,
    /// A generalized position occurs: blank predicate or non-object triple term.
    GeneralizedPosition,
}

/// A complete decision only after both graphs satisfy all admission conditions.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum SchemaFreeOutcome<T> {
    /// One consistent instance of the entire target proves RDFS 1.2 entailment.
    Entailed(SchemaFreeReport),
    /// The free-constructor standard completion supplies a countermodel.
    /// This is not failure to find a proof within a construction/pass budget.
    NotEntailed {
        /// Completed admission/matching work; matching counters are zero if not invoked.
        report: SchemaFreeReport,
        /// The explicit countermodel condition used for this negative decision.
        refutation: SchemaFreeRefutation<T>,
    },
    /// This fragment has no decision for the rejected source/target appearance.
    Unsupported {
        /// Specific failed admission condition.
        restriction: SchemaFreeRestriction,
        /// Exact original root, term, phase and recursive path.
        occurrence: TermOccurrence<T>,
    },
}

/// A refutation condition in the checked source's fresh-atom standard completion.
///
/// This records an observation about a pinned input, not an independently trusted
/// proof object. Keep source/target graph and snapshot identities with the report.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum SchemaFreeRefutation<T> {
    /// No consistent substitution satisfies the ordinary-predicate projection.
    OrdinaryProjection,
    /// A fixed ordinary named subject can denote a fresh atom outside this value space.
    /// This is one chosen model, not a rule that IRIs cannot denote literal values.
    DefaultDatatypeMembership {
        /// Exact shared mandatory default-map datatype.
        datatype: Rdf12Datatype,
        /// Exact original root-subject appearance with target role and path.
        occurrence: TermOccurrence<T>,
    },
}

/// Incomplete admission/matching; never convert these failures into `NotEntailed`.
#[derive(Debug)]
pub enum SchemaFreeError<T, E> {
    /// Opening the selected immutable graph failed.
    Graph {
        /// Owning semantic phase.
        role: LiteralRole,
        /// Backend failure.
        error: E,
    },
    /// Bounded structural traversal failed, including late cursor errors.
    Traversal(OccurrenceError<E>),
    /// Authoritative IRI or blank classification failed for this appearance.
    Metadata {
        /// Exact failed appearance.
        occurrence: TermOccurrence<T>,
        /// Backend failure.
        error: E,
    },
    /// An adapter returned IRI metadata larger than its explicit cap.
    IriLimit {
        /// Exact over-budget appearance.
        occurrence: TermOccurrence<T>,
    },
    /// The shared matcher did not complete.
    Matching(EntailmentError<E>),
    /// The attempt was cancelled/superseded.
    Cancelled,
    /// Work counters cannot represent a completed traversal.
    CounterOverflow,
}
impl<T, E: fmt::Display> fmt::Display for SchemaFreeError<T, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Graph { error, .. } => write!(f, "schema-free graph access failed: {error}"),
            Self::Traversal(error) => error.fmt(f),
            Self::Metadata { error, .. } => write!(f, "schema-free metadata failed: {error}"),
            Self::IriLimit { .. } => f.write_str("schema-free IRI metadata limit exceeded"),
            Self::Matching(error) => error.fmt(f),
            Self::Cancelled => f.write_str("schema-free decision cancelled"),
            Self::CounterOverflow => f.write_str("schema-free work counter overflow"),
        }
    }
}
impl<T: fmt::Debug, E: Error + 'static> Error for SchemaFreeError<T, E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Graph { error, .. } | Self::Metadata { error, .. } => Some(error),
            Self::Traversal(error) => Some(error),
            Self::Matching(error) => Some(error),
            _ => None,
        }
    }
}
