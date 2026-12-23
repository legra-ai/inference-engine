//! Applies the inconsistency rules to the result of the other rules.
use super::{Cardinality, OwlViolation, OwlViolations};
use crate::reasoning::{
    Evidence, Limit, Premises, ReasoningError, ReasoningStore, RoundStep, RuleProgram, RuleRound,
    RunLimits,
    counting::{CountingRule, Literals},
    join::{Joins, Matches},
    program::{Atom, Bindings, Relation, Rule},
};
use rdf_reasoning::OwlContradictionRuleId;
use std::sync::Arc;

type StoreError<S> = ReasoningError<<S as ReasoningStore>::Error>;

/// The inconsistency rules of a selection.
#[derive(Clone, Debug)]
pub(in crate::reasoning) struct Checks {
    // bounded: the inconsistency rules of the shared catalogue.
    rules: Arc<[(OwlContradictionRuleId, RuleProgram)]>,
}
/// What the rules are applied to, and what that has cost.
struct Audit<'a, S: ReasoningStore, V> {
    store: &'a mut S,
    view: &'a S::Snapshot,
    violations: &'a mut V,
    limits: RunLimits,
    /// Examined rows, together with those of the run before.
    examined: &'a mut u64,
}

impl Checks {
    pub fn new(rules: impl Iterator<Item = OwlContradictionRuleId>) -> Self {
        let compiled = rules.map(|rule| (rule, RuleProgram::contradiction(rule)));
        Self {
            rules: compiled.collect(),
        }
    }
    /// The rule, with the fact that it blames as its head.
    fn blaming<T: Clone>(id: OwlContradictionRuleId, mut rule: Rule<T>) -> Rule<T> {
        rule.head = Atom {
            relation: Relation::Violation,
            slots: rule.premises[OwlViolation::<T>::position(id)].slots.clone(),
        };
        rule
    }
    /// The terms that the rules name.
    pub async fn constants<S: ReasoningStore>(
        &self,
        store: &mut S,
    ) -> Result<Vec<S::Term>, StoreError<S>> {
        // bounded: the constants of the finite catalogue.
        let mut constants = Vec::new();
        for (_, program) in self.rules.iter() {
            constants.extend(program.resolve(store).await?.constants());
        }
        Ok(constants)
    }
    /// The same rules without the one that a store with representatives of equal terms
    /// applies itself: it never makes terms equal that are stated to be different.
    fn applied(
        &self,
        merged: bool,
    ) -> impl Iterator<Item = &(OwlContradictionRuleId, RuleProgram)> {
        let rules = self.rules.iter();
        rules.filter(move |(rule, _)| !(merged && *rule == OwlContradictionRuleId::EqDiff1))
    }
    /// Report every match in `view`, in which no other rule derives anything new.
    /// `merged` is whether equal terms have representatives there.
    pub async fn run<S: ReasoningStore>(
        &self,
        store: &mut S,
        view: &S::Snapshot,
        merged: bool,
        limits: RunLimits,
        examined: &mut u64,
        violations: &mut impl OwlViolations<S>,
    ) -> Result<(), StoreError<S>> {
        // bounded: the inconsistency rules of the shared catalogue.
        let (mut plain, mut counting) = (Vec::new(), Vec::new());
        for (id, program) in self.applied(merged) {
            for rule in program.resolve(store).await?.into_rules() {
                let rule = Self::blaming(*id, rule);
                match CountingRule::of(&rule) {
                    Some(rule) => counting.push(rule),
                    None => plain.push(rule),
                }
            }
        }
        let mut audit = Audit {
            store,
            view,
            violations,
            limits,
            examined,
        };
        if !plain.is_empty() {
            audit.apply(&plain).await?;
        }
        for rule in counting {
            audit.apply_to_zeros(&rule).await?;
        }
        Ok(())
    }
}
impl<S: ReasoningStore, V: OwlViolations<S>> Audit<'_, S, V> {
    /// Report every match of a rule that names the number 0, for each literal with that
    /// value.
    async fn apply_to_zeros(&mut self, rule: &CountingRule<S::Term>) -> Result<(), StoreError<S>> {
        let mut literals = Literals::open(rule, Cardinality::Zero, self.view).await?;
        loop {
            let rules = literals.rules(self.store, self.examined, self.limits.matches);
            let rules = rules.await?;
            if rules.is_empty() {
                return Ok(());
            }
            self.apply(&rules).await?;
        }
    }
    fn count(&mut self, rows: u64) -> Result<(), StoreError<S>> {
        *self.examined = self.examined.saturating_add(rows);
        if *self.examined > self.limits.matches.get() {
            return Err(ReasoningError::LimitExceeded(Limit::Matches));
        }
        Ok(())
    }
    /// Report every match of some rules.
    async fn apply(&mut self, rules: &[Rule<S::Term>]) -> Result<(), StoreError<S>> {
        if self.apply_in_bulk(rules).await? {
            return Ok(());
        }
        for rule in rules {
            let mut found = Found(self.violations);
            let mut joins = Joins {
                store: self.store,
                matches: &mut found,
                examined: self.examined,
                limit: self.limits.matches,
            };
            joins.apply(rule, self.view).await?;
        }
        Ok(())
    }
    /// Let the store find the matches, if it can.
    async fn apply_in_bulk(&mut self, rules: &[Rule<S::Term>]) -> Result<bool, StoreError<S>> {
        let round = RuleRound {
            rules,
            view: self.view,
            earlier: None,
            hidden: Arc::new([]),
            review: None,
            reports: true,
        };
        let begun = self.store.begin_round(round).await;
        if !begun.map_err(ReasoningError::Storage)? {
            return Ok(false);
        }
        loop {
            match self
                .store
                .next_step()
                .await
                .map_err(ReasoningError::Storage)?
            {
                RoundStep::Review(inference) => {
                    let Evidence::Rule { rule, premises } = inference.evidence else {
                        unreachable!("the matches of rules have rules as evidence");
                    };
                    let violation = OwlViolation::matched(rule, premises);
                    self.violations.found(self.store, violation).await?;
                }
                RoundStep::Conflict(_) => {
                    unreachable!("the rules of a round make no terms equal")
                }
                RoundStep::Done { matches } => {
                    self.count(matches)?;
                    return Ok(true);
                }
            }
        }
    }
}

struct Found<'a, V>(&'a mut V);
impl<S: ReasoningStore, V: OwlViolations<S>> Matches<S> for Found<'_, V> {
    type Error = ReasoningError<S::Error>;
    async fn found(
        &mut self,
        store: &mut S,
        rule: &Rule<S::Term>,
        bindings: Bindings<S::Term>,
    ) -> Result<(), Self::Error> {
        let premises = Premises::new(rule.evidence(&bindings));
        self.0
            .found(store, OwlViolation::matched(rule.id, premises))
            .await
    }
}
