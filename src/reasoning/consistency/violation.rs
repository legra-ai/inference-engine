//! What contradicts what.
use super::OwlPairRule;
use crate::reasoning::{Premises, ReasoningError, ReasoningStore, RuleReference};
use rdf_reasoning::OwlContradictionRuleId as Id;
use serde::{Deserialize, Serialize};
use std::error::Error;

/// A rule of OWL 2 RL that finds a contradiction.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[non_exhaustive]
pub enum OwlInconsistencyRule {
    /// Its premises are the same for every graph.
    Fixed(Id),
    /// It is about each pair of members of a list.
    Pair(OwlPairRule),
}
use OwlInconsistencyRule::{Fixed, Pair};
impl From<Id> for OwlInconsistencyRule {
    fn from(rule: Id) -> Self {
        Fixed(rule)
    }
}
impl From<OwlPairRule> for OwlInconsistencyRule {
    fn from(rule: OwlPairRule) -> Self {
        Pair(rule)
    }
}

/// Facts that cannot all be true, by one inconsistency rule of OWL 2 RL.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwlViolation<T> {
    /// The rule that all of the facts match.
    pub rule: OwlInconsistencyRule,
    /// The facts, in the order of the premises of the rule. Each is asserted or derived.
    /// For a rule about a list they are that something is of a class and has the list, and
    /// then what two of the members have in common, or that they are equal. The triples of
    /// the list itself are not repeated.
    pub premises: Premises<T>,
}
impl<T> OwlViolation<T> {
    /// What a match of an inconsistency rule says.
    pub(super) fn matched(rule: RuleReference, premises: Premises<T>) -> Self {
        let rule = match rule {
            RuleReference::Contradiction(rule) => Some(Fixed(rule)),
            RuleReference::List(clause) => OwlPairRule::of(clause).map(Pair),
            _ => None,
        };
        let only = "only inconsistency rules are applied to find violations";
        Self {
            rule: rule.unwrap_or_else(|| unreachable!("{only}")),
            premises,
        }
    }
    /// Which premise of a rule is the fact about individuals that should not be there.
    pub(super) const fn position(rule: OwlInconsistencyRule) -> usize {
        match rule {
            Fixed(Id::EqDiff1 | Id::ClsNothing2) => 0,
            Fixed(Id::PrpIrp | Id::PrpAsyp | Id::PrpPdw | Id::CaxDw | Id::ClsCom) => 1,
            Pair(_) => 2,
            Fixed(Id::PrpNpa1 | Id::PrpNpa2 | Id::ClsMaxc1 | Id::ClsMaxqc1 | Id::ClsMaxqc2) => 3,
        }
    }
    /// The fact about individuals that the other facts contradict.
    #[must_use]
    pub fn statement(&self) -> &[T; 3] {
        &self.premises.as_slice()[Self::position(self.rule)]
    }
    /// What the statement contradicts, unless it is part of the statement: the disjoint
    /// property, the disjoint class or complement, the negative property assertion or
    /// the restriction.
    #[must_use]
    pub fn contradicted(&self) -> Option<&T> {
        let premises = self.premises.as_slice();
        match self.rule {
            Fixed(Id::EqDiff1 | Id::PrpIrp | Id::PrpAsyp | Id::ClsNothing2)
            | Pair(OwlPairRule::EqDiff2 | OwlPairRule::EqDiff3) => None,
            Fixed(Id::PrpPdw | Id::CaxDw | Id::ClsCom) => Some(&premises[0][2]),
            Fixed(Id::PrpNpa1 | Id::PrpNpa2 | Id::ClsMaxc1 | Id::ClsMaxqc1 | Id::ClsMaxqc2) => {
                Some(&premises[0][0])
            }
            Pair(OwlPairRule::PrpAdp) => Some(&premises[3][1]),
            Pair(OwlPairRule::CaxAdc) => Some(&premises[3][2]),
        }
    }
}

/// Receives the violations of one graph, one at a time.
///
/// The order is not specified. Where a rule is symmetric, such as that for disjoint
/// classes, facts that state both directions are two violations.
pub trait OwlViolationSink: Send {
    /// Exact source term identity.
    type Term: Clone + Eq + Send + Sync;
    /// Storage failure; losing a violation aborts the run.
    type Error: Error + Send + Sync + 'static;
    /// Accept one violation. The run continues when this completes.
    fn record(
        &mut self,
        violation: OwlViolation<Self::Term>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

/// Decides what happens after a violation, with the store at hand.
pub(crate) trait OwlViolations<S: ReasoningStore>: Send {
    /// An error ends the attempt.
    fn found(
        &mut self,
        store: &mut S,
        violation: OwlViolation<S::Term>,
    ) -> impl Future<Output = Result<(), ReasoningError<S::Error>>> + Send;
}
impl<S, D> OwlViolations<S> for D
where
    S: ReasoningStore,
    D: OwlViolationSink<Term = S::Term, Error = S::Error>,
{
    async fn found(
        &mut self,
        _: &mut S,
        violation: OwlViolation<S::Term>,
    ) -> Result<(), ReasoningError<S::Error>> {
        self.record(violation)
            .await
            .map_err(ReasoningError::Storage)
    }
}

/// Ends the attempt at the first violation.
pub(in crate::reasoning) struct FirstViolation;
impl<S: ReasoningStore> OwlViolations<S> for FirstViolation {
    async fn found(
        &mut self,
        _: &mut S,
        _: OwlViolation<S::Term>,
    ) -> Result<(), ReasoningError<S::Error>> {
        Err(ReasoningError::Inconsistent)
    }
}
