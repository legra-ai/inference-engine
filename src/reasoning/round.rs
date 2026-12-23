//! One application of the rules.
use super::{
    Evidence, Inference, Limit, Premises, ReasoningError, ReasoningStore, RoundStep, RuleRound,
    RunLimits, RunReport, Staging, TripleSource,
    join::{Joins, Matches},
    program::{Bindings, Rule},
};
use std::sync::Arc;

/// The views of one round.
pub(super) struct Round<'a, P> {
    /// Every tuple known at the start of the round.
    pub view: &'a P,
    /// A view on which every rule was applied before.
    pub earlier: Option<&'a P>,
}
impl<P: TripleSource> Round<'_, P> {
    /// Apply every rule once.
    pub async fn derive<S>(
        &self,
        store: &mut S,
        rules: &[Rule<P::Term>],
        limits: RunLimits,
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<(), ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = P::Term, Error = P::Error, Snapshot = P>,
    {
        if !self.in_bulk(store, rules, limits, staging, report).await? {
            for rule in rules {
                let mut joins = Joins {
                    store,
                    matches: staging,
                    examined: &mut report.matches,
                    limit: limits.matches,
                };
                self.apply(rule, &mut joins).await?;
            }
        }
        staging.settle(store).await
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
        loop {
            match store.next_step().await.map_err(ReasoningError::Storage)? {
                RoundStep::Review(inference) => staging.stage(store, inference).await?,
                RoundStep::Conflict(_) => {
                    unreachable!("the rules of a round make no terms equal")
                }
                RoundStep::Done { matches } => {
                    report.matches = report.matches.saturating_add(matches);
                    if report.matches > limits.matches.get() {
                        return Err(ReasoningError::LimitExceeded(Limit::Matches));
                    }
                    return Ok(true);
                }
            }
        }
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
