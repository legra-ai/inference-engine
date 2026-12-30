//! Parts of node expressions that are only evaluated under a condition.
//!
//! The standard wants a branch without a use not to be evaluated, so it cannot fail. If the
//! data decides which branch is used, it also decides whether the expression fails.
use super::{
    checks::{Check, PartName},
    choice::Choice,
    distinct::Distinct,
    evaluation::{Evaluated, Evaluation},
};
use crate::shacl::EvaluationFailure;
use crate::sparql_rl::RuleElement;

impl Evaluation<'_> {
    /// Evaluate an expression that is only used if one of the conditions holds.
    pub(super) fn under<T: Default>(
        &mut self,
        conditions: &[Vec<RuleElement>],
        evaluate: impl FnOnce(&mut Self) -> Evaluated<T>,
    ) -> Evaluated<T> {
        if conditions.is_empty() {
            return Ok(T::default());
        }
        let since = self.checks.len();
        let is_certain = conditions.iter().any(Vec::is_empty);
        let outside = self.is_conditional;
        self.is_conditional |= !is_certain;
        let found = evaluate(self);
        self.is_conditional = outside;
        let found = found?;
        self.only_under(conditions, since)?;
        Ok(found)
    }
    /// The checks since then are about something that is evaluated under one of the conditions.
    fn only_under(&mut self, conditions: &[Vec<RuleElement>], since: usize) -> Evaluated<()> {
        let checks = self.checks.split_off(since);
        self.refuse_too_many(since + checks.len().saturating_mul(conditions.len()))?;
        let mut under = Vec::new();
        for condition in conditions {
            under.extend(checks.iter().map(|check| Check {
                elements: [&condition[..], &check.elements].concat().distinct(),
                part: check.part.clone(),
                failure: check.failure,
            }));
        }
        self.checks.extend(under.distinct());
        Ok(())
    }
    /// What an expression gives that fails each time that it is evaluated.
    pub(super) fn failing(
        &mut self,
        part: PartName,
        failure: EvaluationFailure,
    ) -> Evaluated<Vec<Choice>> {
        if !self.is_conditional {
            return Err(self.failure(part.as_str(), failure));
        }
        self.fails(Vec::new(), &part, failure)?;
        Ok(Vec::new())
    }
}
