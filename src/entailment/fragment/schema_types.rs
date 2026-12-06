use super::Rdfs12FragmentRestriction;
use crate::{
    entailment::EntailmentReport,
    reasoning::{RunReport, TermOccurrence},
};
use serde::{Deserialize, Serialize};

/// Completed admission to the literal-free ordinary-schema model-existence theorem.
///
/// This observation applies only to the immutable selected source and RDF 1.2's
/// mandatory default datatype map. Keep its snapshot and term-domain identity
/// alongside it. Deserializing this counter is not independent proof validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rdfs12SchemaConsistencyReport {
    /// Every examined source appearance, including recursive and repeated terms.
    pub source_occurrences: u64,
}

/// Affirmative consistency within the checked ordinary-schema source grammar.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Rdfs12SchemaConsistencyOutcome<T> {
    /// The completely admitted source has an RDFS interpretation under the default map.
    Consistent(Rdfs12SchemaConsistencyReport),
    /// This model theorem does not cover the source; no consistency verdict follows.
    Unsupported {
        /// Exact condition outside the proven source grammar.
        restriction: Rdfs12FragmentRestriction,
        /// Original selected root, term, role and recursive occurrence path.
        occurrence: TermOccurrence<T>,
    },
}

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
