use crate::{
    entailment::{NumericValueLimits, ValueModelLimits},
    reasoning::LiteralRuleSelection,
};
use rdf_reasoning::RdfMappedDatatypeSet;
use serde::{Deserialize, Serialize};
use std::num::NonZeroU64;

// Under the mandatory map every region is infinite: no resource is constrained
// and no typing beyond its own datatype is entailed, so these bounds never bind.
const DEFAULT_MAP_LIMITS: ValueModelLimits = ValueModelLimits::MINIMUM;

/// Explicitly selected datatypes extending the RDF regime's mandatory map.
///
/// Recognition is never inferred from encountered literals or declarations.
/// `values` bounds one lexical buffer and all selected payload reads of the
/// attempt; `work` bounds native metadata, read and interpretation steps;
/// `models` bounds the value-assignment countermodel search.
#[derive(Clone, Copy, Debug)]
pub struct Rdf12SelectedMap {
    pub(in crate::entailment) selected: LiteralRuleSelection,
    pub(in crate::entailment) values: NumericValueLimits,
    pub(in crate::entailment) work: NonZeroU64,
    pub(in crate::entailment) models: ValueModelLimits,
}
impl Rdf12SelectedMap {
    /// Select datatypes and their explicit value-operation and model budgets.
    pub fn new(
        selected: impl Into<LiteralRuleSelection>,
        values: NumericValueLimits,
        work: NonZeroU64,
        models: ValueModelLimits,
    ) -> Self {
        Self {
            selected: selected.into(),
            values,
            work,
            models,
        }
    }

    /// Also select these datatypes, with the same budgets.
    #[must_use]
    pub(in crate::entailment) fn with(mut self, datatypes: LiteralRuleSelection) -> Self {
        self.selected = self.selected.union(datatypes);
        self
    }

    /// The mapped datatypes with the value-model bounds of an optional selection.
    pub(in crate::entailment) fn value_map(
        selected: Option<Self>,
    ) -> (RdfMappedDatatypeSet, ValueModelLimits) {
        match selected {
            Some(map) => (map.selected.mapped(), map.models),
            None => (RdfMappedDatatypeSet::with_defaults([]), DEFAULT_MAP_LIMITS),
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
    /// Novel value-membership and entailed datatype typing tuples.
    pub inferred: u64,
    /// Typed resources given a distinct value of their minimal region.
    pub free: u64,
    /// Typed blanks occurring only in datatype typings; any value fits them.
    pub isolated: u64,
    /// Typed resources whose value was chosen by case analysis.
    pub constrained: u64,
    /// Value assignments checked by matching.
    pub models: u64,
}
