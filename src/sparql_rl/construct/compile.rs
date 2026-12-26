//! Compiles rules that run together with others in no particular order.
use super::{ConstructError, OrderMatters};
use crate::reasoning::RuleProgram;
use crate::sparql_rl::{
    Element, ExecutionError, MatchedGraph, Negation, Rule, RuleLimits, lowering::Lowering,
    well_formed::WellFormedness,
};
use crate::sparql_syntax::{BuiltInFunction, Expression, Position, Variable};
use datalog_structural_model::RuleIndex;
use std::collections::HashSet;

impl Rule {
    /// The program of this rule alone, which can run together with others until nothing is new.
    /// `index` tells it from the others.
    ///
    /// # Errors
    /// The rule is not well-formed, the engine cannot run it, or the result depends on when it
    /// runs.
    pub(crate) fn compile(
        &self,
        index: usize,
        limits: &RuleLimits,
    ) -> Result<RuleProgram, ConstructError> {
        WellFormedness::check(index, self)?;
        if let Some((position, reason)) = self.order_matters() {
            return Err(ConstructError::OrderMatters { position, reason });
        }
        let lowered = Lowering::alone(index, self, limits).map_err(ExecutionError::from)?;
        let program = RuleProgram::for_rules(lowered.program(), |_| RuleIndex::new(index));
        Ok(program.map_err(|error| ExecutionError::Program {
            rule: Some(Box::new(self.label(index))),
            error: Box::new(error),
        })?)
    }
    fn order_matters(&self) -> Option<(Position, OrderMatters)> {
        let mut has_target = false;
        // bounded: variables that one rule names.
        let mut given = HashSet::new();
        for part in &self.body {
            let reason = match &part.element {
                Element::Triple(pattern) => {
                    pattern.visit_variables(&mut |variable| {
                        given.insert(variable);
                    });
                    None
                }
                Element::Target(target) => {
                    has_target = true;
                    target.pattern.visit_variables(&mut |variable| {
                        given.insert(variable);
                    });
                    None
                }
                Element::Filter(condition) => condition.makes_terms(),
                Element::Set(set) => {
                    given.insert(&set.variable);
                    set.expression.makes_terms()
                }
                // Without a target, a rule about the base graph always has the same result.
                Element::Not(negation) => {
                    let is_base = self.graph == MatchedGraph::Base;
                    let is_same = is_base && !has_target
                        || (is_base || negation.graph == MatchedGraph::Base)
                            && !negation.reads(&given);
                    (!is_same).then_some(OrderMatters::NotExists)
                }
                Element::Group(_) => {
                    let is_same = self.graph == MatchedGraph::Base && !has_target;
                    (!is_same).then_some(OrderMatters::Aggregate)
                }
            };
            if let Some(reason) = reason {
                return Some((part.position, reason));
            }
        }
        let mut makes_nodes = false;
        for template in &self.head {
            template.visit_blank_nodes(&mut |_| makes_nodes = true);
        }
        makes_nodes.then_some((self.position, OrderMatters::NewTerms))
    }
}
impl Negation {
    /// Whether one of its filters needs a value from outside. The engine then looks for the
    /// absence of each solution so far, and later ones are not among them.
    fn reads(&self, given: &HashSet<&Variable>) -> bool {
        // bounded: variables that one rule names.
        let mut matched = HashSet::new();
        for part in &self.body {
            if let Element::Triple(pattern) = &part.element {
                pattern.visit_variables(&mut |variable| {
                    matched.insert(variable);
                });
            }
        }
        let mut reads = false;
        for part in &self.body {
            if let Element::Filter(condition) = &part.element {
                condition.visit_variables(&mut |variable| {
                    reads |= given.contains(variable) && !matched.contains(variable);
                });
            }
        }
        reads
    }
}
impl Expression {
    fn makes_terms(&self) -> Option<OrderMatters> {
        let mut makes_some = false;
        self.visit(&mut |part| {
            makes_some |= matches!(
                part,
                Self::BuiltIn(call) if matches!(
                    call.function,
                    BuiltInFunction::BNode | BuiltInFunction::Uuid | BuiltInFunction::StrUuid
                )
            );
        });
        makes_some.then_some(OrderMatters::NewTerms)
    }
}
