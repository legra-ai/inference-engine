use super::rule::RuleLowering;
use super::symbols::Atoms;
use super::{LoweredLayer, LoweredRuleSet, LoweredRules, LoweringError, LoweringErrorReason};
#[cfg(feature = "engine")]
use crate::reasoning::CONCLUDED_TRIPLE_RELATION;
use crate::sparql_rl::{CheckedRuleSet, MatchedGraph, Rule, RuleLimits};
use datalog_structural_model::{
    Literal, PredicateSymbol, Program, ProgramValidationError, RuleIndex,
};

/// Translates a rule set.
pub(in crate::sparql_rl) struct Lowering<'a> {
    rules: &'a [Rule],
    /// The number of the first of them.
    first: usize,
    limits: &'a RuleLimits,
    concludes: PredicateSymbol,
    // bounded: rules of one rule set.
    without_conclusion: Vec<RuleIndex>,
}
impl<'a> Lowering<'a> {
    pub fn rule_set(
        checked: &'a CheckedRuleSet,
        limits: &'a RuleLimits,
    ) -> Result<LoweredRuleSet, LoweringError> {
        // bounded: written out in the data blocks of one rule set.
        let mut facts = Vec::new();
        for block in checked.rule_set().data() {
            for triple in &block.triples {
                let fact = Atoms::fact(triple).map_err(|reason| LoweringError {
                    position: block.position,
                    rule: None,
                    reason,
                })?;
                facts.push(fact);
            }
        }
        let mut lowering = Self {
            rules: checked.rule_set().rules(),
            first: 0,
            limits,
            concludes: MatchedGraph::Everything.relation(),
            without_conclusion: Vec::new(),
        };
        let layers = checked.layers().iter().map(|layer| {
            Ok(LoweredLayer {
                once: lowering.program(&layer.once)?,
                repeated: lowering.program(&layer.repeated)?,
            })
        });
        let layers = layers.collect::<Result<_, _>>()?;
        lowering.without_conclusion.sort_unstable();
        Ok(LoweredRuleSet {
            facts,
            layers,
            without_conclusion: lowering.without_conclusion,
        })
    }
    /// Translate one rule, which has this number among others. What it concludes has a relation
    /// of its own, so its order does not depend on whether it also reads that.
    #[cfg(feature = "engine")]
    pub fn alone(
        index: usize,
        rule: &'a Rule,
        limits: &'a RuleLimits,
    ) -> Result<LoweredRules, LoweringError> {
        let mut lowering = Self {
            rules: std::slice::from_ref(rule),
            first: index,
            limits,
            concludes: PredicateSymbol::new(CONCLUDED_TRIPLE_RELATION),
            without_conclusion: Vec::new(),
        };
        lowering.program(&[RuleIndex::new(index)])
    }
    fn rule(&self, index: RuleIndex) -> &'a Rule {
        &self.rules[index.get() - self.first]
    }
    fn program(&mut self, members: &[RuleIndex]) -> Result<LoweredRules, LoweringError> {
        // bounded: some per element of the rules of one rule set.
        let mut rules = Vec::new();
        let mut origins = Vec::new();
        for &member in members {
            let lowered =
                RuleLowering::lower(member.get(), self.rule(member), self.concludes.clone())?;
            if lowered.is_empty() {
                self.without_conclusion.push(member);
            }
            origins.resize(origins.len() + lowered.len(), member);
            rules.extend(lowered);
        }
        let Some(&first) = origins.first() else {
            return Ok(LoweredRules::default());
        };
        // To order the program, the model compares each atom of a body with each head.
        let limit = self.limits.comparisons();
        let heads: usize = rules.iter().map(|rule| rule.head.atoms().count()).sum();
        let read: usize = rules.iter().map(|rule| Self::atoms(&rule.body)).sum();
        if heads.saturating_mul(read) > limit {
            let reason = LoweringErrorReason::TooManyComparisons { limit };
            return Err(self.error(first, reason));
        }
        match Program::try_new(rules) {
            Ok(program) => Ok(LoweredRules { program, origins }),
            Err(error) => {
                let rule = Self::rejected(&error).and_then(|rule| origins.get(rule.get()));
                let reason = match error {
                    ProgramValidationError::UnstratifiableCycle(_) => LoweringErrorReason::NoOrder,
                    error => LoweringErrorReason::Rejected(Box::new(error)),
                };
                Err(self.error(*rule.unwrap_or(&first), reason))
            }
        }
    }
    fn atoms(body: &[Literal]) -> usize {
        let count = |literal: &Literal| match literal {
            Literal::Positive(_) | Literal::Negative(_) => 1,
            Literal::Aggregate(aggregate) => Self::atoms(&aggregate.inner_body),
            // Lowering makes no other literals that have atoms.
            _ => 0,
        };
        body.iter().map(count).sum()
    }
    fn error(&self, rule: RuleIndex, reason: LoweringErrorReason) -> LoweringError {
        let label = self.rule(rule).label(rule.get());
        LoweringError {
            position: label.position,
            rule: Some(Box::new(label)),
            reason,
        }
    }
    /// The rule of the program that an error is about.
    fn rejected(error: &ProgramValidationError) -> Option<RuleIndex> {
        use ProgramValidationError as Problem;
        match error {
            Problem::UnsafeRule { rule, .. }
            | Problem::UnusedExistentialVariable { rule, .. }
            | Problem::ExistentialVariableBoundInBody { rule, .. }
            | Problem::UnsafeNegation { rule, .. }
            | Problem::UnsafeFilter { rule, .. }
            | Problem::UnsafeBind { rule, .. }
            | Problem::UnsafeAggregate { rule, .. }
            | Problem::NestedAggregateInInnerBody { rule, .. }
            | Problem::NegationUnderEqualityMode { rule, .. }
            | Problem::AggregationUnderEqualityMode { rule, .. }
            | Problem::SkolemInBodyAtom { rule, .. }
            | Problem::TripleTermNestingExceeded { rule, .. }
            | Problem::InvalidSkolemArguments { rule, .. }
            | Problem::BodyLengthExceeded { rule, .. } => Some(*rule),
            Problem::UnstratifiableCycle(cycle) => Some(cycle.edge.consumer),
            // The others are about the whole program, or new in the model.
            _ => None,
        }
    }
}
