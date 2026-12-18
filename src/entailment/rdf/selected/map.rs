use crate::{entailment::NumericValueLimits, reasoning::LiteralRuleSelection};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU64;

/// Explicitly selected datatypes extending the RDF regime's mandatory map.
///
/// Recognition is never inferred from encountered literals or declarations.
/// `values` bounds one lexical buffer and all selected payload reads of the
/// attempt; `work` bounds native metadata, read and interpretation steps.
#[derive(Clone, Copy, Debug)]
pub struct Rdf12SelectedMap {
    pub(in crate::entailment::rdf) selected: LiteralRuleSelection,
    pub(in crate::entailment::rdf) values: NumericValueLimits,
    pub(in crate::entailment::rdf) work: NonZeroU64,
}
impl Rdf12SelectedMap {
    /// Select datatypes and their explicit value-operation budgets.
    pub fn new(
        selected: impl Into<LiteralRuleSelection>,
        values: NumericValueLimits,
        work: NonZeroU64,
    ) -> Self {
        Self {
            selected: selected.into(),
            values,
            work,
        }
    }

    /// The selected datatypes; empty means the mandatory map only.
    pub const fn selection(&self) -> LiteralRuleSelection {
        self.selected
    }
}

/// Completed counters of the selected-datatype phases.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rdf12SelectedReport {
    /// Selected source and target literal appearances whose payload was read.
    pub literals: u64,
    /// Aggregate selected lexical bytes, including repeated comparison operands.
    pub lexical_bytes: u64,
    /// Novel value-membership typing tuples.
    pub inferred: u64,
}
