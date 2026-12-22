use super::lowering::Lowering;
use super::{DependencyGraph, Layer, LoweredRuleSet, LoweringError, RuleLimits, RuleSet};

/// A rule set whose rules are well-formed and have an order. Only
/// [`RuleSet::check`] makes one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedRuleSet {
    rules: RuleSet,
    dependencies: DependencyGraph,
    // bounded: at most one per rule.
    layers: Vec<Layer>,
}
impl CheckedRuleSet {
    pub(super) const fn new(
        rules: RuleSet,
        dependencies: DependencyGraph,
        layers: Vec<Layer>,
    ) -> Self {
        Self {
            rules,
            dependencies,
            layers,
        }
    }
    /// The rule set.
    #[must_use]
    pub const fn rule_set(&self) -> &RuleSet {
        &self.rules
    }
    /// Which rules read what other rules conclude.
    #[must_use]
    pub const fn dependencies(&self) -> &DependencyGraph {
        &self.dependencies
    }
    /// The layers (strata) of rules, in the order in which they have to run.
    #[must_use]
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }
    /// Translate to Datalog, without changing what the rules mean.
    ///
    /// # Errors
    /// The first rule that uses something that Datalog programs of the shared model
    /// cannot say, or a limit that is exceeded. Nothing is left out.
    pub fn lower(&self, limits: &RuleLimits) -> Result<LoweredRuleSet, LoweringError> {
        Lowering::rule_set(self, limits)
    }
}
