//! One application of the rules.
use super::{
    Evidence, Inference, Premises, ReasoningError, ReasoningStore, RuleRound, RunLimits, RunReport,
    Staging, TripleSource,
    join::{Joins, Matches},
    program::{Bindings, Relation, Rule, Stage},
};
use std::sync::Arc;

/// The views of one round.
pub(super) struct Round<'a, P> {
    /// Every tuple known at the start of the round.
    pub view: &'a P,
    /// A view on which every rule was applied before, but for those that are new.
    pub earlier: Option<&'a P>,
    /// A view on which the new rules of the stage were applied before.
    pub earlier_of_new: Option<&'a P>,
    /// Whether the store gives equal terms one representative.
    pub merged: bool,
}
impl<'a, P: TripleSource> Round<'a, P> {
    /// A round in which all rules have read the same.
    pub const fn new(view: &'a P, earlier: Option<&'a P>, merged: bool) -> Self {
        Self {
            view,
            earlier,
            earlier_of_new: earlier,
            merged,
        }
    }
    /// Apply every rule once.
    pub async fn derive<S>(
        &self,
        store: &mut S,
        stage: &Stage<'_, P::Term>,
        limits: RunLimits,
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<(), ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = P::Term, Error = P::Error, Snapshot = P>,
    {
        for group in [&stage.defining, &stage.concluding] {
            // All rules have mostly read the same, and then take one round in bulk.
            let is_same = match (self.earlier, self.earlier_of_new) {
                (Some(one), Some(other)) => std::ptr::eq(one, other),
                (one, other) => one.is_none() && other.is_none(),
            };
            let parts = match is_same {
                true => [(group.all, self.earlier), (&[], None)],
                false => [
                    (group.settled, self.earlier),
                    (group.new, self.earlier_of_new),
                ],
            };
            for (rules, earlier) in parts.into_iter().filter(|(rules, _)| !rules.is_empty()) {
                let part = Self { earlier, ..*self };
                let definitions = stage.definitions;
                part.derive_part(store, [rules, definitions], limits, staging, report)
                    .await?;
            }
        }
        staging.settle(store).await
    }
    /// Apply some rules that have read the same. The second list defines the relations of
    /// the program.
    async fn derive_part<S>(
        &self,
        store: &mut S,
        [rules, definitions]: [&[Rule<P::Term>]; 2],
        limits: RunLimits,
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<(), ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = P::Term, Error = P::Error, Snapshot = P>,
    {
        if self.in_bulk(store, rules, limits, staging, report).await? {
            return Ok(());
        }
        let mut all = rules.iter().chain(definitions);
        if all.any(|rule| {
            !rule.calculations.is_empty() || rule.grouping.is_some() || rule.reads_groups()
        }) {
            return Err(ReasoningError::UnsupportedCalculation);
        }
        if rules.iter().chain(definitions).any(Rule::reads_input) {
            return Err(ReasoningError::UnknownInput);
        }
        // The rows of other relations are never stored here, but looked for when needed.
        for rule in rules.iter().filter(|rule| rule.defines().is_none()) {
            if self.merged && rule.reads_triple_terms() {
                // Terms that became equal can make a rule match without a new fact.
                return Err(ReasoningError::UnknownTripleTerm);
            }
            if rule.has_negation() {
                if self.merged {
                    return Err(ReasoningError::UnsupportedNegation);
                }
                let rule = (rule, definitions);
                Box::pin(self.derive_negating(store, rule, limits, staging, report)).await?;
                continue;
            }
            let mut joins = Joins {
                store,
                matches: staging,
                examined: &mut report.matches,
                limit: limits.matches,
            };
            self.apply(rule, &mut joins).await?;
        }
        Ok(())
    }
    /// Let the store evaluate a round by itself, if it can.
    async fn in_bulk<S>(
        &self,
        store: &mut S,
        rules: &[Rule<P::Term>],
        limits: RunLimits,
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<bool, ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = P::Term, Error = P::Error, Snapshot = P>,
    {
        let bulk = RuleRound {
            rules,
            view: self.view,
            earlier: self.earlier,
            hidden: Arc::new([]),
            review: None,
            reports: false,
        };
        let begun = store.begin_round(bulk).await;
        if !begun.map_err(ReasoningError::Storage)? {
            return Ok(false);
        }
        staging.finish_round(store, limits, report).await?;
        Ok(true)
    }

    /// Find every match that `earlier` alone does not have.
    pub async fn apply<S, M>(
        &self,
        rule: &Rule<P::Term>,
        joins: &mut Joins<'_, S, M>,
    ) -> Result<(), M::Error>
    where
        M: Matches<S>,
        S: ReasoningStore<Term = P::Term, Error = P::Error, Snapshot = P>,
    {
        let Some(earlier) = self.earlier else {
            return joins.apply(rule, self.view).await;
        };
        for (first, premise) in rule.premises.iter().enumerate() {
            if premise.relation == Relation::TripleTerm {
                // What a term consists of never changes, so nothing new starts here.
                continue;
            }
            let probe = premise.probe(&rule.unbound());
            let added = self.view.scan_added(earlier, probe).await;
            let Some(rows) = added.map_err(ReasoningError::Storage)? else {
                return joins.apply(rule, self.view).await;
            };
            // A match with several new tuples is found from the first of them only:
            // the premises before it read the earlier view.
            let relation = |premise| if premise < first { earlier } else { self.view };
            joins.apply_from(first, rows, rule, relation).await?;
        }
        Ok(())
    }
}

impl<S: ReasoningStore> Matches<S> for Staging {
    type Error = ReasoningError<S::Error>;
    async fn found(
        &mut self,
        store: &mut S,
        rule: &Rule<S::Term>,
        bindings: Bindings<S::Term>,
    ) -> Result<(), Self::Error> {
        let triple = rule.head.ground(&bindings);
        let premises = rule.evidence(&bindings);
        // Reflexive schema facts make many rules restate one of their premises.
        if premises.contains(&triple) {
            return Ok(());
        }
        let evidence = Evidence::Rule {
            rule: rule.id,
            premises: Premises::new(premises),
        };
        self.stage(store, Inference { triple, evidence }).await
    }
}
