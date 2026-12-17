//! Positive datatype proofs through the shared matcher and exact native values.
pub(super) mod access;
pub(super) mod compare;
mod selection;
pub(crate) mod values;

use super::{EntailmentError, EntailmentLimits, SimpleEntailment};
use crate::reasoning::{LiteralTermAccess, TripleSource};
pub use selection::NumericDatatypeSelection;
use serde::{Deserialize, Serialize};
use std::{error::Error, fmt};
pub use values::ValueError as NumericValueError;
use xsd_datatypes::{XSD_NUMERIC_INTERPRETATION_MAX_BYTES, XsdNumericDatatype};

/// Configuration outside the currently implemented native value operations.
///
/// Integer, decimal, float, double and int have native value operations.
#[derive(Debug, Eq, PartialEq)]
pub enum NumericConfigurationError {
    /// This datatype has no value operation in this execution slice.
    UnsupportedDatatype(XsdNumericDatatype),
    /// A lexical buffer larger than the shared interpreter's hard bound was requested.
    LiteralLimit,
}
impl fmt::Display for NumericConfigurationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedDatatype(d) => write!(f, "unsupported numeric operation: {}", d.iri()),
            Self::LiteralLimit => {
                f.write_str("numeric literal limit exceeds shared interpreter bound")
            }
        }
    }
}
impl Error for NumericConfigurationError {}

/// Per-value temporary lexical storage and attempt-wide lexical-read budgets.
#[derive(Clone, Copy, Debug)]
pub struct NumericValueLimits {
    pub(crate) maximum_literal: usize,
    pub(crate) maximum_total: u64,
}
impl NumericValueLimits {
    /// Bound one lexical buffer (at most the shared 1 MiB limit) and all payload
    /// reads across the attempt, including repeated comparison operands.
    /// Zero permits EOF probes only; a nonempty payload then produces an error.
    pub const fn new(
        maximum_literal: usize,
        maximum_total: u64,
    ) -> Result<Self, NumericConfigurationError> {
        if maximum_literal > XSD_NUMERIC_INTERPRETATION_MAX_BYTES {
            return Err(NumericConfigurationError::LiteralLimit);
        }
        Ok(Self {
            maximum_literal,
            maximum_total,
        })
    }
}
/// Completed positive-search observations; retain caller-owned graph/snapshot identities.
/// Serialized counters do not validate a proof or establish source consistency.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumericProofReport {
    /// Capped target patterns read through successful EOF.
    pub target_triples: u32,
    /// Shared matcher and native structural/metadata/read/interpretation work.
    pub steps: u64,
    /// Actual numeric lexical bytes read, including repeated comparison operands.
    pub lexical_bytes: u64,
}
/// Positive datatype entailment search, deliberately distinct from negative decisions.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum NumericProofOutcome {
    /// A consistent substitution proves the target in every selected D-interpretation.
    Proved(NumericProofReport),
    /// No proof was found by this procedure; this never asserts non-entailment.
    Unsupported(NumericProofReport),
}
/// Reuse the bounded graph matcher with explicitly selected integer, decimal,
/// float, double, int and `rdf:XMLLiteral` values.
///
/// Terms keep their exact RDF identities. Values are interpreted by `xsd-datatypes`
/// on demand and compared exactly. The default datatype map is not expanded by
/// encountering numeric literals. Other requested numeric operations fail at construction.
/// This service neither saturates a graph nor certifies source consistency.
pub struct NumericProofSearch {
    matching: EntailmentLimits,
    values: NumericValueLimits,
    selected: NumericDatatypeSelection,
}
impl NumericProofSearch {
    /// Select the implemented native operations explicitly and retain finite budgets.
    /// Duplicate datatype selections are idempotent, as datatype maps are sets.
    pub fn new(
        selected: &[XsdNumericDatatype],
        matching: EntailmentLimits,
        values: NumericValueLimits,
    ) -> Result<Self, NumericConfigurationError> {
        Ok(Self {
            matching,
            values,
            selected: NumericDatatypeSelection::try_new(selected)?,
        })
    }
    /// Also select the `rdf:XMLLiteral` value mapping: equal normalized DOM
    /// fragments are equal values, and no XMLLiteral equals a numeric value.
    #[must_use]
    pub const fn with_xml_literal(mut self, id: rdf_reasoning::RdfXmlLiteralRuleId) -> Self {
        self.selected = self.selected.with_xml_literal(id);
        self
    }
    /// Search the immutable selected graph for one consistent target substitution.
    ///
    /// Both views and term access share an exact ID domain, including scoped blanks.
    /// Graph-local or union scope is supplied by the caller's views. No relation,
    /// graph dictionary, value index or equality closure is retained. Comparison
    /// uses the same matcher as simple entailment; identity-only probes are disabled
    /// because they can hide equal numeric values with different RDF term IDs.
    /// A backend value index may optimize that contract in a later implementation.
    ///
    /// Retained state is capped by matching limits, two exact values and one lexical
    /// buffer bounded by `NumericValueLimits`. Target EOF precedes search. Every
    /// inspected numeric payload reaches EOF; storage/metadata/UTF-8/lexical failures,
    /// cancellation and resource exhaustion are errors, including after a pending match.
    /// Unread source rows are not an admission or consistency inspection. Missing
    /// positive matches return `Unsupported`, never a negative semantic verdict.
    pub async fn check<S, Q, A>(
        &self,
        source: &S,
        target: &Q,
        access: &A,
    ) -> Result<NumericProofOutcome, EntailmentError<NumericValueError<S::Error>>>
    where
        S: TripleSource,
        Q: TripleSource<Term = S::Term, Error = S::Error>,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
    {
        let mut comparison = compare::Comparison::new(
            access,
            self.selected,
            values::LexicalBudget::new(self.values),
            self.matching,
        );
        let report = SimpleEntailment::new(self.matching)
            .check_equivalent(
                &access::Graph(source),
                &access::Graph(target),
                &access::Access(access),
                &mut comparison,
            )
            .await?;
        let observation = NumericProofReport {
            target_triples: report.target_triples,
            steps: report.steps,
            lexical_bytes: comparison.lexical_bytes(),
        };
        Ok(if report.entailed {
            NumericProofOutcome::Proved(observation)
        } else {
            NumericProofOutcome::Unsupported(observation)
        })
    }
}
