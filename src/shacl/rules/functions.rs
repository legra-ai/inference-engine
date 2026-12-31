//! Functions of SPARQL in node expressions, and when they fail.
//!
//! An argument is one node. If one has none, the function gives none either. If one has
//! several, or the function has no result, the expression fails, and then the run does. That
//! depends on the data, so `Check`s look for it.
use super::{
    calls::Call,
    checks::{Check, PartName},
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

impl Evaluation<'_> {
    /// The result of a function for each combination of its arguments.
    pub(super) fn function(
        &mut self,
        function: SparqlFunction,
        arguments: &[Box<Expression>],
    ) -> Evaluated<Vec<Choice>> {
        if Self::handles_errors(function) {
            return self.with_errors(function, arguments);
        }
        let part = PartName::from(function);
        for argument in arguments {
            if self
                .constants(argument)
                .is_some_and(|nodes| nodes.len() > 1)
            {
                return self.failing(part, EvaluationFailure::SeveralValues);
            }
        }
        let calls = self.combinations(&part, arguments)?;
        let operation = Operation::of(function);
        let operation = operation.expect("the reader refuses all others");
        self.calls.makers += usize::from(operation.makes_terms());
        if operation.makes_terms() && arguments.is_empty() {
            return Ok(vec![self.new_term(operation)]);
        }
        let mut results = Vec::with_capacity(calls.len());
        for Call {
            mut elements,
            arguments,
        } in calls
        {
            let can_fail = !arguments.is_empty();
            let arguments = arguments.into_iter().map(Calculation::from);
            let expression = operation.call(arguments.collect());
            if can_fail {
                let mut failing = elements.clone();
                failing.push(Element::Filter(expression.clone().has_no_value()).here());
                self.fails(failing, &part, EvaluationFailure::NoResult)?;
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
    /// A variable for a new term. A calculation can be there several times, and each time it
    /// would make another term. What is translated again has the terms that it had before.
    pub(super) fn new_term(&mut self, operation: Operation) -> Choice {
        if let Some(place) = self.again
            && let Some(Element::Set(made)) = self.made.get(place).map(|made| &made.element)
        {
            let node = TermPattern::Variable(made.variable.clone());
            let elements = vec![self.made[place].clone()];
            self.again = Some(place + 1);
            return Choice { elements, node };
        }
        let (variable, expression) = (self.fresh(), operation.call(Vec::new()));
        let node = TermPattern::Variable(variable.clone());
        let made = Element::Set(Assignment {
            variable,
            expression,
        });
        let elements = vec![made.here()];
        self.made.extend(elements.iter().cloned());
        Choice { elements, node }
    }
    /// Remember a pattern that only matches if an expression fails.
    pub(super) fn fails(
        &mut self,
        elements: Vec<RuleElement>,
        part: &PartName,
        failure: EvaluationFailure,
    ) -> Evaluated<()> {
        if !self.is_checked {
            self.checks.push(Check {
                elements,
                part: part.clone(),
                failure,
            });
        }
        self.refuse_too_many(self.checks.len())
    }
    /// The choices of an expression that fails if it gives several nodes.
    pub(super) fn one_node(
        &mut self,
        part: &PartName,
        expression: &Expression,
        failure: EvaluationFailure,
    ) -> Evaluated<Vec<Choice>> {
        let place = self.place();
        let choices = self.nodes(expression)?;
        let after = self.again.replace(place);
        let checked = self.check(part, expression, &choices, failure);
        self.again = after;
        checked?;
        Ok(choices)
    }
    /// Look for several nodes of an expression that has to give one. These are its choices.
    fn check(
        &mut self,
        part: &PartName,
        argument: &Expression,
        choices: &[Choice],
        failure: EvaluationFailure,
    ) -> Evaluated<()> {
        if self.is_checked || self.is_one_at_most(argument) {
            return Ok(());
        }
        // The same patterns with other variables, but the same new terms.
        self.is_checked = true;
        let several = self.several(argument, choices);
        self.is_checked = false;
        for elements in several? {
            self.fails(elements, part, failure)?;
        }
        Ok(())
    }
    /// Whether an expression gives no more than one node in any graph.
    pub(super) fn is_one_at_most(&self, expression: &Expression) -> bool {
        match expression.form() {
            // A call with several fails itself.
            Form::Sparql { .. } | Form::CustomList { .. } | Form::Aggregate { .. } => true,
            Form::Distinct(inner) => self.is_one_at_most(inner),
            Form::Concat(members) => {
                let known = members.iter().map(|member| self.length(member));
                known.sum::<Option<usize>>().is_some_and(|sum| sum < 2)
            }
            Form::If { branches, .. } => {
                let mut branches = branches.then().into_iter().chain(branches.otherwise());
                branches.all(|branch| self.is_one_at_most(branch))
            }
            _ => self.length(expression).is_some_and(|length| length < 2),
        }
    }
    /// Patterns of which one matches if an expression gives more than one node. `choices` are
    /// its own, and the next new term is its first one.
    fn several(
        &mut self,
        expression: &Expression,
        choices: &[Choice],
    ) -> Evaluated<Vec<Vec<RuleElement>>> {
        let mut found = Vec::new();
        match expression.form() {
            _ if self.is_one_at_most(expression) => {}
            // A list that is written out can have the same node twice.
            _ if self.length(expression).is_some_and(|length| length > 1) => {
                found.push(Vec::new());
            }
            Form::Concat(members) => {
                // The same node counts as often as it is there.
                let mut before: Vec<Choice> = Vec::new();
                for member in members {
                    let place = self.again;
                    let nodes = self.nodes(member)?;
                    let after = std::mem::replace(&mut self.again, place);
                    found.extend(self.several(member, &nodes)?);
                    self.again = after;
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
                    let several = self.under(&conditions, |evaluation| {
                        let place = evaluation.again;
                        let nodes = evaluation.nodes(branch)?;
                        let after = std::mem::replace(&mut evaluation.again, place);
                        let several = evaluation.several(branch, &nodes)?;
                        evaluation.again = after;
                        Ok(several)
                    })?;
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
    pub(super) fn has_no_value(self) -> Self {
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
