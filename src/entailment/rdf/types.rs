use super::Rdf12SelectedReport;
use crate::{
    entailment::{EntailmentLimits, EntailmentReport},
    reasoning::{
        DatatypeConflictLimits, LexicalViolation, LiteralOccurrence, LiteralTypingLimits,
        OccurrenceLimits, SourceLiteralLimits, TermOccurrence,
    },
};
use rdf_reasoning::{RdfSelectedDatatype, RdfSelectedValueError};
use serde::{Deserialize, Serialize};
use std::num::{NonZeroU32, NonZeroU64};

/// Explicit serialized budgets for one RDF entailment attempt; no defaults.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rdf12EntailmentConfig {
    /// Cumulative novel RDF, container and `rdfD1a` axioms.
    pub axioms: NonZeroU64,
    /// Depth, appearance and work caps for each immutable traversal.
    pub traversal: OccurrenceLimits,
    /// Literal validation caps, applied separately to source and target.
    pub inspection: SourceLiteralLimits,
    /// GrdfD1 occurrence, output and lexical-byte caps.
    pub literals: LiteralTypingLimits,
    /// Novel `rdfD2` property-typing output cap.
    pub properties: NonZeroU64,
    /// Disjoint default-datatype membership scan caps.
    pub conflicts: DatatypeConflictLimits,
    /// Target matching caps; exhaustion is an error, never non-entailment.
    pub search: EntailmentLimits,
    /// Maximum owned metadata bytes for one classified IRI.
    pub iri_bytes: NonZeroU32,
}

/// Completed counters; serialized observations are not independent proofs.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rdf12EntailmentReport {
    /// Source appearances admitted, including repeated keys.
    pub source_occurrences: u64,
    /// Target appearances admitted, including repeated keys.
    pub target_occurrences: u64,
    /// Validated source and target literal appearances.
    pub literals: u64,
    /// Aggregate streamed lexical bytes.
    pub lexical_bytes: u64,
    /// Novel axiom and existential-witness tuples.
    pub seeded: u64,
    /// Novel GrdfD1 and `rdfD2` tuples.
    pub inferred: u64,
    /// Final consistent matching counters, when matching ran.
    pub matching: Option<EntailmentReport>,
    /// Selected-datatype counters; zero when only the mandatory map is used.
    pub selected: Rdf12SelectedReport,
}

/// Why the source does not RDF-entail the target.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Rdf12Refutation<T> {
    /// The canonical model of the source closure towards the target falsifies it.
    CanonicalModel,
    /// A recognized target literal has no denotation, so no model satisfies the
    /// target while the consistent source has a model.
    IllTypedTargetLiteral {
        /// Exact target literal occurrence.
        occurrence: LiteralOccurrence<T>,
        /// First violation reported by the shared lexical semantics.
        violation: LexicalViolation,
    },
    /// A selected target literal has no value, so no model satisfies the target
    /// while the consistent source has a model.
    IllTypedSelectedTargetLiteral {
        /// Selected datatype whose lexical space excludes the form.
        rule: RdfSelectedDatatype,
        /// Exact target literal occurrence.
        occurrence: LiteralOccurrence<T>,
        /// Shared ill-typed lexical evidence.
        error: RdfSelectedValueError,
    },
}

/// Input outside the graphs this procedure decides.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Rdf12Restriction {
    /// RDF 1.2 triple terms are outside the admitted fragment.
    TripleTerm,
    /// A literal subject or non-IRI predicate is generalized RDF, not RDF.
    GeneralizedPosition,
    /// A source resource is typed by a selected datatype; finite and overlapping
    /// value spaces can force it to equal a named value.
    SelectedDatatypeMember,
    /// A target blank node is typed by a selected datatype; it may require a
    /// value in an intersection of overlapping value spaces.
    SelectedDatatypeVariable,
}

/// Completed RDF entailment decision under the mandatory map and any selected datatypes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Rdf12EntailmentOutcome<T> {
    /// The source closure towards the target simply entails the target.
    Entailed(Rdf12EntailmentReport),
    /// A checked countermodel exists.
    NotEntailed {
        /// Completed counters.
        report: Rdf12EntailmentReport,
        /// The countermodel justification.
        refutation: Rdf12Refutation<T>,
    },
    /// The source is unsatisfiable; diagnostics went to the caller's sink.
    Inconsistent(Rdf12EntailmentReport),
    /// Input outside the admitted fragment; no verdict.
    Unsupported {
        /// The violated admission condition.
        restriction: Rdf12Restriction,
        /// The first offending appearance.
        occurrence: TermOccurrence<T>,
    },
}
