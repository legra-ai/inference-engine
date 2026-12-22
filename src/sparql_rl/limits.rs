use serde::{Deserialize, Serialize};

/// Bounds on a rule set that nobody checked before, besides
/// [`SyntaxLimits`](crate::sparql_syntax::SyntaxLimits).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleLimits {
    rules: usize,
    body_elements: usize,
    comparisons: usize,
}
impl RuleLimits {
    /// 10,000 rules, 1,024 elements in a body and 16,000,000 comparisons.
    #[must_use]
    pub const fn standard() -> Self {
        Self {
            rules: 10_000,
            body_elements: 1_024,
            comparisons: 16_000_000,
        }
    }
    /// Accept up to this many rules.
    #[must_use]
    pub const fn with_rules(mut self, rules: usize) -> Self {
        self.rules = rules;
        self
    }
    /// Accept bodies with up to this many triple patterns, filters, assignments,
    /// negations and groups, the ones inside a negation or group included.
    #[must_use]
    pub const fn with_body_elements(mut self, elements: usize) -> Self {
        self.body_elements = elements;
        self
    }
    /// Compare up to this many pairs of a pattern and a template to find out which
    /// rules depend on each other.
    #[must_use]
    pub const fn with_comparisons(mut self, comparisons: usize) -> Self {
        self.comparisons = comparisons;
        self
    }
    /// The most rules.
    #[must_use]
    pub const fn rules(&self) -> usize {
        self.rules
    }
    /// The most elements in the body of a rule.
    #[must_use]
    pub const fn body_elements(&self) -> usize {
        self.body_elements
    }
    /// The most pairs of a pattern and a template.
    #[must_use]
    pub const fn comparisons(&self) -> usize {
        self.comparisons
    }
}
impl Default for RuleLimits {
    fn default() -> Self {
        Self::standard()
    }
}
