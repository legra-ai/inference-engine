use crate::{
    entailment::{EntailmentError, EntailmentLimits, NumericValueError},
    reasoning::{
        LiteralError, LiteralOccurrence, LiteralRole, LiteralTypingError, OccurrenceError,
        OccurrenceLimits, ReasoningError, TermOccurrence,
    },
};
use rdf_reasoning::Rdf12Datatype;
use serde::{Deserialize, Serialize};
use std::{error::Error, fmt, num::NonZeroU32};

/// Explicit admission, cumulative search and per-IRI metadata budgets; no defaults.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rdfs12FragmentLimits {
    pub(super) traversal: OccurrenceLimits,
    pub(super) search: EntailmentLimits,
    pub(super) iri_bytes: NonZeroU32,
}
impl Rdfs12FragmentLimits {
    /// Bound admission/probe traversals and total property/denotation-probe plus matching work.
    /// IRI reads and blank checks occur at most once per admitted appearance.
    pub const fn new(
        traversal: OccurrenceLimits,
        search: EntailmentLimits,
        iri_bytes: NonZeroU32,
    ) -> Self {
        Self {
            traversal,
            search,
            iri_bytes,
        }
    }
}

/// Completed work for a decision within the checked RDFS source fragment.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rdfs12FragmentReport {
    /// Fully examined source appearances, including recursive/repeated paths.
    pub source_occurrences: u64,
    /// Fully examined target appearances, including recursive/repeated paths.
    pub target_occurrences: u64,
    /// Ordinary-predicate patterns retained; zero when matching was not invoked.
    pub projected_target_triples: u32,
    /// Cumulative charged property/denotation-probe and matching work; zero before search.
    pub search_steps: u64,
}

/// A condition outside this proven fragment, not a non-entailment witness.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Rdfs12FragmentRestriction {
    /// An asserted standard-predicate root is outside the selected source grammar.
    UnsupportedSourceSchema,
    /// A literal appears in either graph; no lexical payload was inspected.
    Literal,
    /// Ordinary constraints matched, but a standard-predicate constraint remains unproved.
    UnresolvedStandardConstraint,
    /// A generalized position occurs: blank predicate or non-object triple term.
    GeneralizedPosition,
    /// A selected numeric literal's complete lexical form has no prescribed value.
    /// In the source this means no selected D-interpretation satisfies the graph.
    IllTypedLiteral,
    /// A value case can equate a triple term or a name of the RDF, RDFS or XSD
    /// vocabulary with another resource, because too few values exist to keep
    /// them apart, or equates a component of a triple term that is typed by a
    /// datatype. The ordinary-schema model does not cover such an equality.
    DatatypeRestrictedExtension,
}

/// A complete decision only after both graphs satisfy all admission conditions.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Rdfs12FragmentOutcome<T> {
    /// One consistent instance of the entire target proves RDFS 1.2 entailment.
    Entailed(Rdfs12FragmentReport),
    /// The free-constructor standard completion supplies a countermodel.
    /// This is not failure to find a proof within a construction/pass budget.
    NotEntailed {
        /// Completed admission/search work; search counters are zero if not invoked.
        report: Rdfs12FragmentReport,
        /// The explicit countermodel condition used for this negative decision.
        refutation: Rdfs12FragmentRefutation<T>,
    },
    /// This fragment has no decision for the rejected source/target appearance.
    Unsupported {
        /// Specific failed admission condition.
        restriction: Rdfs12FragmentRestriction,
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
pub enum Rdfs12FragmentRefutation<T> {
    /// This nested triple term has no value in the selective-property source model.
    /// Its fixed predicate is neither a source predicate nor declared a property.
    TripleTermPredicate {
        /// Exact nested target predicate appearance, including its parent triple term.
        occurrence: TermOccurrence<T>,
    },
    /// No consistent substitution satisfies the ordinary-predicate projection.
    OrdinaryProjection,
    /// In a selective-property completion, this fixed ordinary name is not a property.
    /// All scoped source predicates and asserted property declarations were inspected.
    NamedPropertyMembership {
        /// Exact original root-subject appearance of the unforced property claim.
        occurrence: TermOccurrence<T>,
    },
    /// A fixed ordinary named subject can denote a fresh atom outside this value space.
    /// This is one chosen model, not a rule that IRIs cannot denote literal values.
    DefaultDatatypeMembership {
        /// Exact shared mandatory default-map datatype.
        datatype: Rdf12Datatype,
        /// Exact original root-subject appearance with target role and path.
        occurrence: TermOccurrence<T>,
    },
}

/// Incomplete admission/search; never convert these failures into semantic verdicts.
#[derive(Debug)]
#[non_exhaustive]
pub enum Rdfs12FragmentError<T, E> {
    /// Opening the selected immutable graph failed.
    Graph {
        /// Owning semantic phase.
        role: LiteralRole,
        /// Backend failure.
        error: E,
    },
    /// Bounded structural traversal failed, including late cursor errors.
    Traversal(OccurrenceError<E>),
    /// Authoritative term metadata or opening a literal reader failed.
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
    /// A literal leaf has no authoritative payload reader.
    MissingLiteral {
        /// Exact root, role, term and recursive path whose reader was absent.
        occurrence: TermOccurrence<T>,
    },
    /// A selected source literal failed complete transport/metadata inspection.
    Literal {
        /// Exact immutable source literal appearance.
        occurrence: LiteralOccurrence<T>,
        /// Payload, metadata, cancellation or lexical byte-budget failure.
        error: LiteralError<E>,
    },
    /// Property/denotation candidate search or shared matching did not complete.
    Search(EntailmentError<E>),
    /// The ordinary-schema method could not complete its structural rule closure.
    Core(ReasoningError<E>),
    /// Fresh scratch does not contain exactly the selected asserted source.
    InitialState {
        /// One tuple present in exactly one of the two initial snapshots.
        triple: [T; 3],
    },
    /// A backend exact-identity probe returned a different tuple.
    InitialProbe {
        /// Exact requested tuple.
        expected: [T; 3],
        /// Backend tuple that violated the probe contract.
        observed: [T; 3],
    },
    /// An authoritative source or completed-closure schema probe returned a different tuple.
    SchemaProbe {
        /// Exact requested schema pair.
        expected: [T; 3],
        /// Backend tuple that violated the fully bound probe.
        observed: [T; 3],
    },
    /// The attempt was cancelled/superseded.
    Cancelled,
    /// Work counters cannot represent a completed traversal.
    CounterOverflow,
    /// Complete selected numeric/default literal inspection failed; no semantic verdict.
    NumericLiteral(LiteralTypingError<T, E>),
    /// A selected numeric value read or interpretation failed; never ill-typed evidence.
    NumericValue {
        /// Exact admitted literal appearance.
        occurrence: TermOccurrence<T>,
        /// Storage, metadata, UTF-8, capacity, budget or cancellation failure.
        error: NumericValueError<E>,
    },
    /// Value-aware ordinary-projection matching did not complete.
    NumericSearch(EntailmentError<NumericValueError<E>>),
    /// Giving datatype-typed resources literal values failed or hit a budget.
    ValueModels(crate::entailment::ValueModelError<E>),
}
impl<T, E: fmt::Display> fmt::Display for Rdfs12FragmentError<T, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Graph { error, .. } => write!(f, "RDFS fragment graph access failed: {error}"),
            Self::Traversal(error) => error.fmt(f),
            Self::Metadata { error, .. } => write!(f, "RDFS fragment metadata failed: {error}"),
            Self::IriLimit { .. } => f.write_str("RDFS fragment IRI metadata limit exceeded"),
            Self::MissingLiteral { .. } => f.write_str("RDFS source literal reader is missing"),
            Self::Literal { error, .. } => error.fmt(f),
            Self::Search(error) => error.fmt(f),
            Self::Core(error) => error.fmt(f),
            Self::InitialState { .. } => {
                f.write_str("RDFS scratch differs from the selected initial source")
            }
            Self::InitialProbe { .. } => {
                f.write_str("RDFS initial-state exact probe returned a different tuple")
            }
            Self::SchemaProbe { .. } => {
                f.write_str("RDFS schema exact probe returned a different tuple")
            }
            Self::Cancelled => f.write_str("RDFS fragment decision cancelled"),
            Self::CounterOverflow => f.write_str("RDFS fragment work counter overflow"),
            Self::NumericLiteral(error) => error.fmt(f),
            Self::NumericValue { error, .. } => error.fmt(f),
            Self::NumericSearch(error) => error.fmt(f),
            Self::ValueModels(error) => error.fmt(f),
        }
    }
}
impl<T: fmt::Debug, E: Error + 'static> Error for Rdfs12FragmentError<T, E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Graph { error, .. } | Self::Metadata { error, .. } => Some(error),
            Self::Traversal(error) => Some(error),
            Self::Search(error) => Some(error),
            Self::Core(error) => Some(error),
            Self::Literal { error, .. } => Some(error),
            Self::NumericLiteral(error) => error.source(),
            Self::NumericValue { error, .. } => Some(error),
            Self::NumericSearch(error) => Some(error),
            Self::ValueModels(error) => Some(error),
            _ => None,
        }
    }
}

impl<T, E> From<crate::entailment::ValueModelError<E>> for Rdfs12FragmentError<T, E> {
    fn from(error: crate::entailment::ValueModelError<E>) -> Self {
        match error {
            crate::entailment::ValueModelError::Cancelled => Self::Cancelled,
            error => Self::ValueModels(error),
        }
    }
}
