//! Applies the inconsistency rules to the result of the other rules.
use super::{Cardinality, OwlViolation, OwlViolations};
use crate::reasoning::{
    Evidence, Limit, Premises, ReasoningError, ReasoningStore, RoundStep, RuleProgram, RuleRound,
    RunLimits, TripleCursor, TripleSource,
    join::{Joins, Matches},
    program::{Atom, Bindings, Relation, Rule, Slot},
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
/// One rule over the terms of a store. Its head is the fact that it blames.
struct Check<T> {
    rule: Rule<T>,
    /// The variable that has to be a literal with the value 0.
    zero: Option<usize>,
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
        let mut checks = Vec::new();
        for (id, program) in self.applied(merged) {
            let rules = program.resolve(store).await?.into_rules();
            checks.extend(rules.map(|rule| Check::new(*id, rule)));
        }
        let (plain, counting): (Vec<_>, Vec<_>) =
            checks.into_iter().partition(|check| check.zero.is_none());
        let plain: Vec<_> = plain.into_iter().map(|check| check.rule).collect();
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
        for check in counting {
            audit.apply_to_zeros(&check).await?;
        }
        Ok(())
    }
}
impl<T: Clone + Eq> Check<T> {
    fn new(id: OwlContradictionRuleId, mut rule: Rule<T>) -> Self {
        let zero = rule
            .premises
            .iter()
            .position(|premise| premise.relation == Relation::ZeroCardinality);
        let zero = zero.map(|premise| match rule.premises.remove(premise).slots[..] {
            [Slot::Variable(variable)] => variable,
            _ => unreachable!("the shared catalogue has a variable for the literal"),
        });
        rule.head = Atom {
            relation: Relation::Violation,
            slots: rule.premises[OwlViolation::<T>::position(id)].slots.clone(),
        };
        Self { rule, zero }
    }
    /// The rule for one literal with the value 0.
    fn with_zero(&self, literal: &T) -> Rule<T> {
        let filled = |atom: &Atom<T>| Atom {
            relation: atom.relation,
            slots: atom
                .slots
                .iter()
                .map(|slot| match slot {
                    Slot::Variable(variable) if Some(*variable) == self.zero => {
                        Slot::Constant(literal.clone())
                    }
                    slot => slot.clone(),
                })
                .collect(),
        };
        Rule {
            premises: self.rule.premises.iter().map(filled).collect(),
            ..self.rule.clone()
        }
    }
}
impl<S: ReasoningStore, V: OwlViolations<S>> Audit<'_, S, V> {
    /// Literals with the value 0 that are looked for together.
    const ZEROS: usize = 16;

    /// Report every match of a rule that names the number 0, for each literal with that
    /// value. The first premise has the literal as its object.
    async fn apply_to_zeros(&mut self, check: &Check<S::Term>) -> Result<(), StoreError<S>> {
        let limits = check.rule.premises[0].probe(&check.rule.unbound());
        let rows = self.view.scan(limits).await;
        let mut rows = rows.map_err(ReasoningError::Storage)?;
        // bounded: ZEROS literals.
        let mut zeros: Vec<S::Term> = Vec::new();
        // Most stores have the rows with one object together.
        let mut last = None;
        while let Some([_, _, literal]) = rows.next().await.map_err(ReasoningError::Storage)? {
            self.examine().await?;
            if last.as_ref() == Some(&literal) || zeros.contains(&literal) {
                continue;
            }
            if self.is_zero(&literal).await? {
                if zeros.len() == Self::ZEROS {
                    self.apply_with(check, &zeros).await?;
                    zeros.clear();
                }
                zeros.push(literal.clone());
            }
            last = Some(literal);
        }
        self.apply_with(check, &zeros).await
    }
    async fn is_zero(&mut self, literal: &S::Term) -> Result<bool, StoreError<S>> {
        let cardinality = self.store.cardinality(literal).await;
        match cardinality.map_err(ReasoningError::Storage)? {
            Cardinality::Zero => Ok(true),
            Cardinality::Other => Ok(false),
            Cardinality::Unknown => Err(ReasoningError::UnknownCardinality),
        }
    }
    async fn apply_with(
        &mut self,
        check: &Check<S::Term>,
        zeros: &[S::Term],
    ) -> Result<(), StoreError<S>> {
        if zeros.is_empty() {
            return Ok(());
        }
        // bounded: ZEROS rules.
        let rules: Vec<_> = zeros.iter().map(|zero| check.with_zero(zero)).collect();
        self.apply(&rules).await
    }
    async fn examine(&mut self) -> Result<(), StoreError<S>> {
        self.count(1)?;
        crate::cooperative::checkpoint(*self.examined).await;
        if self.store.is_cancelled() {
            return Err(ReasoningError::Cancelled);
        }
        Ok(())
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
