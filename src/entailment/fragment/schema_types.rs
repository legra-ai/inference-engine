use super::Rdfs12FragmentRestriction;
use crate::{
    entailment::EntailmentReport,
    reasoning::{RunReport, TermOccurrence},
};
use serde::{Deserialize, Serialize};

/// Completed ordinary-schema closure and consistent target-projection work.
///
/// Keep the selected source/target snapshot identities with this observation.
/// A serialized report is not an independently trusted proof certificate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rdfs12SchemaReport {
    /// Fully examined original source appearances, including nested terms.
    pub source_occurrences: u64,
    /// Fully examined original target appearances, including nested terms.
    pub target_occurrences: u64,
    /// Work proving that scratch initially equals the selected source exactly.
    pub initial_state_steps: u64,
    /// Completed fourteen-clause RDF/RDFS structural rule fixpoint.
    pub structural: RunReport,
    /// Matching work, including the initial-state work as a cumulative prefix.
    pub matching: EntailmentReport,
}

/// An RDFS decision restricted to the admitted ordinary-schema source grammar.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Rdfs12SchemaOutcome<T> {
    /// The completed structural closure contains a consistent instance of the target.
    Entailed(Rdfs12SchemaReport),
    /// The ordinary projection has no consistent match in the completed closure.
    /// Its failure supplies the ordinary-subproperty countermodel; this is not
    /// failure to find a positive proof within an incomplete rule schedule.
    NotEntailed(Rdfs12SchemaReport),
    /// Admission failed or a matched projection leaves standard constraints unresolved.
    Unsupported {
        /// Exact condition outside the proven decision fragment.
        restriction: Rdfs12FragmentRestriction,
        /// Original source/target root, term, role and recursive occurrence path.
        occurrence: TermOccurrence<T>,
    },
}
