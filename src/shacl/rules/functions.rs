//! Functions of SPARQL in node expressions, and when they fail.
//!
//! An argument is one node. If one has none, the function gives none either. If one has
//! several, or the function has no result, the expression fails, and then the run does. That
//! depends on the data, so `Check`s look for it.
use super::{
    checks::Check,
    choice::Choice,
    evaluation::{Evaluated, Evaluation, Form},
};
use crate::shacl::{EvaluationFailure, expression::Expression, operation::Operation};
use crate::sparql_rl::{
    Assignment, BuiltInCall, BuiltInFunction, Element, Expression as Calculation, RuleElement,
    TermPattern, UnaryOperator,
};
use rdf_structural_model::Literal;
use shacl_structural_model::SparqlFunction;

/// What the arguments of a function can be together.
#[derive(Default)]
struct Call {
    // bounded: by the size of one expression, as the other one.
    elements: Vec<RuleElement>,
    arguments: Vec<Calculation>,
}
impl Evaluation<'_> {
    /// The result of a function for each combination of its arguments.
    pub(super) fn function(
        &mut self,
        function: SparqlFunction,
        arguments: &[Box<Expression>],
    ) -> Evaluated<Vec<Choice>> {
        let name = function.as_iri();
        let mut calls = vec![Call::default()];
        for argument in arguments {
            if Self::constants(argument).is_some_and(|nodes| nodes.len() > 1) {
                return Err(self.failure(name, EvaluationFailure::SeveralValues));
            }
            let choices = self.nodes(argument)?;
            self.check(function, argument, &choices)?;
            self.refuse_too_many(calls.len().saturating_mul(choices.len()))?;
            let longer = calls.iter().flat_map(|call| {
                choices.iter().map(|choice| Call {
                    elements: [&call.elements[..], &choice.elements].concat(),
                    arguments: [&call.arguments[..], &[choice.node.clone().into()]].concat(),
                })
            });
            calls = longer.collect();
        }
        let operation = Operation::of(function);
        let operation = operation.expect("the reader refuses all others");
        let mut results = Vec::with_capacity(calls.len());
        for Call {
            mut elements,
            arguments,
        } in calls
        {
            let can_fail = !arguments.is_empty();
            let expression = operation.call(arguments);
            if can_fail {
                let mut failing = elements.clone();
                failing.push(Element::Filter(expression.clone().has_no_value()).here());
                self.fails(failing, function, EvaluationFailure::NoResult)?;
            }
            let variable = self.fresh();
            let set = Assignment {
                variable: variable.clone(),
                expression,
            };
            elements.push(Element::Set(set).here());
            results.push(Choice {
                elements,
                node: TermPattern::Variable(variable),
            });
        }
        Ok(results)
    }
    /// Remember a pattern that only matches if the use of a function fails.
    fn fails(
        &mut self,
        elements: Vec<RuleElement>,
        function: SparqlFunction,
        failure: EvaluationFailure,
    ) -> Evaluated<()> {
        if !self.is_checked {
            self.checks.push(Check {
                elements,
                property: function.as_iri(),
                failure,
            });
        }
        self.refuse_too_many(self.checks.len())
    }
    /// The checks since then are about a branch that is evaluated under one of the conditions.
    pub(super) fn only_under(
        &mut self,
        conditions: &[Vec<RuleElement>],
        since: usize,
    ) -> Evaluated<()> {
        let checks = self.checks.split_off(since);
        self.refuse_too_many(since + checks.len().saturating_mul(conditions.len()))?;
        for condition in conditions {
            self.checks.extend(checks.iter().map(|check| Check {
                elements: [&condition[..], &check.elements].concat(),
                ..*check
            }));
        }
        Ok(())
    }
    /// Look for several nodes of an argument, whose choices these are.
    fn check(
        &mut self,
        function: SparqlFunction,
        argument: &Expression,
        choices: &[Choice],
    ) -> Evaluated<()> {
        if self.is_checked || Self::is_one_at_most(argument) {
            return Ok(());
        }
        // The same patterns with other variables.
        self.is_checked = true;
        let several = self.several(argument, choices);
        self.is_checked = false;
        for elements in several? {
            self.fails(elements, function, EvaluationFailure::SeveralValues)?;
        }
        Ok(())
    }
    /// Whether an expression gives no more than one node in any graph.
    fn is_one_at_most(expression: &Expression) -> bool {
        match expression.form() {
            Form::Sparql { .. } => true,
            Form::Distinct(inner) => Self::is_one_at_most(inner),
            Form::Concat(members) => {
                let known = members.iter().map(|member| Self::length(member));
                known.sum::<Option<usize>>().is_some_and(|sum| sum < 2)
            }
            Form::If { branches, .. } => {
                let mut branches = branches.then().into_iter().chain(branches.otherwise());
                branches.all(|branch| Self::is_one_at_most(branch))
            }
            _ => Self::length(expression).is_some_and(|length| length < 2),
        }
    }
    /// Patterns of which one matches if an expression gives more than one node. `choices` are
    /// its own.
    fn several(
        &mut self,
        expression: &Expression,
        choices: &[Choice],
    ) -> Evaluated<Vec<Vec<RuleElement>>> {
        let mut found = Vec::new();
        match expression.form() {
            _ if Self::is_one_at_most(expression) => {}
            // A list that is written out can have the same node twice.
            _ if Self::length(expression).is_some_and(|length| length > 1) => {
                found.push(Vec::new());
            }
            Form::Concat(members) => {
                // The same node counts as often as it is there.
                let mut before: Vec<Choice> = Vec::new();
                for member in members {
                    let nodes = self.nodes(member)?;
                    found.extend(self.several(member, &nodes)?);
                    let pairs = before.len().saturating_mul(nodes.len());
                    self.refuse_too_many(found.len().saturating_add(pairs))?;
                    for one in &before {
                        let pairs = nodes.iter().map(|other| one.beside(other));
                        found.extend(pairs);
                    }
                    before.extend(nodes);
                }
            }
            Form::If {
                condition,
                branches,
            } => {
                let [holds, fails] = self.cases(condition)?;
                let cases = [(holds, branches.then()), (fails, branches.otherwise())];
                for (conditions, branch) in cases {
                    let Some(branch) = branch else { continue };
                    let nodes = self.nodes(branch)?;
                    let several = self.several(branch, &nodes)?;
                    let more = conditions.len().saturating_mul(several.len());
                    self.refuse_too_many(found.len().saturating_add(more))?;
                    for condition in &conditions {
                        let several = several.iter();
                        found.extend(several.map(|part| [&condition[..], part].concat()));
                    }
                }
            }
            // All others give each node once.
            _ => {
                let others = self.nodes(expression)?;
                self.refuse_too_many(choices.len().saturating_mul(others.len()))?;
                for (place, one) in choices.iter().enumerate() {
                    for other in &others[place..] {
                        if one.node == other.node {
                            continue;
                        }
                        let same = Self::same(one.node.clone(), other.node.clone());
                        let mut elements = one.beside(other);
                        elements.push(Element::Filter(same.negated()).here());
                        found.push(elements);
                    }
                }
            }
        }
        Ok(found)
    }
    /// Whether two nodes are the same.
    pub(super) fn same(one: TermPattern, other: TermPattern) -> Calculation {
        Calculation::BuiltIn(BuiltInCall {
            function: BuiltInFunction::SameTerm,
            arguments: vec![one.into(), other.into()],
            base: None,
        })
    }
}
impl Choice {
    /// What matches if both give a node.
    fn beside(&self, other: &Self) -> Vec<RuleElement> {
        [&self.elements[..], &other.elements].concat()
    }
}
impl From<Literal> for TermPattern {
    fn from(literal: Literal) -> Self {
        Self::Literal(literal)
    }
}
impl From<TermPattern> for Calculation {
    fn from(node: TermPattern) -> Self {
        match node {
            TermPattern::Variable(variable) => Self::Variable(variable),
            TermPattern::Iri(iri) => Self::Iri(iri),
            TermPattern::Literal(literal) => Self::Literal(literal),
            TermPattern::Triple(triple) => Self::Triple(triple),
            TermPattern::BlankNode(_) => unreachable!("no expression gives one as a constant"),
        }
    }
}
impl Calculation {
    pub(super) fn negated(self) -> Self {
        Self::Unary {
            operator: UnaryOperator::Not,
            operand: Box::new(self),
        }
    }
    /// Whether it is an error. A value is always the same term as itself.
    fn has_no_value(self) -> Self {
        let same = |value: Self| BuiltInCall {
            function: BuiltInFunction::SameTerm,
            arguments: vec![value.clone(), value],
            base: None,
        };
        let has_value = BuiltInCall {
            function: BuiltInFunction::Coalesce,
            arguments: vec![
                Self::BuiltIn(same(self)),
                Self::Literal(Evaluation::boolean(false)),
            ],
            base: None,
        };
        Self::BuiltIn(has_value).negated()
    }
}
