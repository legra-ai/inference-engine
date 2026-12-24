//! The rules that make two values equal where a restriction allows at most one.
use super::{
    Cardinality, ReasoningError, ReasoningStore, RuleProgram, RunLimits, RunReport, Staging,
    counting::{CountingRule, Literals},
    program::Stage,
    round::Round,
};
use rdf_reasoning::OwlCardinalityRuleId;
use std::sync::Arc;

/// The rules for a maximum cardinality of 1.
#[derive(Clone, Debug)]
pub(super) struct SingleRules(
    // bounded: the three rules of the shared catalogue.
    Arc<[RuleProgram]>,
);
/// The same over the terms of a store.
pub(super) struct Singles<T>(
    // bounded: as `SingleRules`.
    Vec<CountingRule<T>>,
);
impl SingleRules {
    pub fn new(rules: impl Iterator<Item = OwlCardinalityRuleId>) -> Self {
        Self(rules.map(RuleProgram::single).collect())
    }
    pub async fn resolve<S: ReasoningStore>(
        &self,
        store: &mut S,
    ) -> Result<Singles<S::Term>, ReasoningError<S::Error>> {
        // bounded: the three rules of the shared catalogue.
        let mut singles = Vec::new();
        for program in self.0.iter() {
            let rules = program.resolve(store).await?.into_rules();
            singles.extend(rules.filter_map(|rule| CountingRule::of(&rule)));
        }
        Ok(Singles(singles))
    }
}
impl<T: Clone + Eq + Send + Sync> Singles<T> {
    /// Each rule, and the literals that it can be about.
    pub fn rules(&self) -> impl Iterator<Item = &CountingRule<T>> {
        self.0.iter()
    }
    /// The number that these rules are about.
    pub const NUMBER: Cardinality = Cardinality::One;

    /// Derive what the rules say, as [`Round::derive`] does for others.
    pub async fn derive<S>(
        &self,
        store: &mut S,
        round: &Round<'_, S::Snapshot>,
        limits: RunLimits,
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<(), ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = T>,
    {
        for rule in self.rules() {
            let mut literals = Literals::open(rule, Self::NUMBER, round.view).await?;
            loop {
                let rules = literals
                    .rules(store, &mut report.matches, limits.matches)
                    .await?;
                if rules.is_empty() {
                    break;
                }
                let stage = Stage::of(&rules);
                round.derive(store, &stage, limits, staging, report).await?;
            }
        }
        Ok(())
    }
}
