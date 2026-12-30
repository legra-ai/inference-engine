//! Calls of functions that the shapes graph makes of node expressions.
//!
//! A function that takes a list has its arguments before its body: each is one node, also if the
//! body has it twice or not at all. The reader puts the body of the other ones in their place.
use super::{
    checks::{Check, PartName},
    choice::Choice,
    distinct::Distinct,
    evaluation::{Evaluated, Evaluation},
};
use crate::shacl::{EvaluationFailure, ShapeProblem, expression::Expression};
use crate::sparql_rl::{RuleElement, RuleLimits, TermPattern};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use shacl_structural_model::ArgumentKey;
use std::collections::HashMap;

/// What the arguments of a function can be together.
#[derive(Clone, Default, Eq, Hash, PartialEq)]
pub(super) struct Call {
    // bounded: by the size of one expression, as the other one.
    pub elements: Vec<RuleElement>,
    pub arguments: Vec<TermPattern>,
}
/// A function with its arguments, and how it is evaluated.
#[derive(Eq, Hash, PartialEq)]
struct BodyCall {
    function: PartName,
    // bounded: by the size of one expression.
    arguments: Vec<TermPattern>,
    is_checked: bool,
    is_conditional: bool,
}
/// What the body of a function gives.
struct Body {
    // bounded: `Evaluation::most`, as the other one.
    nodes: Vec<Choice>,
    checks: Vec<Check>,
}
/// What the bodies of functions gave so far. The same call has the same variables, so equal parts
/// of a rule are recognized.
#[derive(Default)]
pub(super) struct Calls {
    // bounded: `Evaluation::CALLED`.
    known: HashMap<BodyCall, Body>,
    /// How many parts the bodies had that were evaluated.
    parts: usize,
    /// How many functions so far make a new value each time, such as `UUID`.
    pub makers: usize,
}
impl Evaluation<'_> {
    /// More parts of the bodies of all calls together are too many.
    const CALLED: usize = 1 << 16;

    /// Each combination of the nodes that the arguments of a function can be.
    pub(super) fn combinations(
        &mut self,
        part: &PartName,
        arguments: &[Box<Expression>],
    ) -> Evaluated<Vec<Call>> {
        let mut calls = vec![Call::default()];
        for argument in arguments {
            let choices = self.nodes(argument)?;
            let failure = EvaluationFailure::SeveralValues;
            self.check(part, argument, &choices, failure)?;
            self.refuse_too_many(calls.len().saturating_mul(choices.len()))?;
            let longer = calls.iter().flat_map(|call| {
                choices.iter().map(|choice| Call {
                    elements: [&call.elements[..], &choice.elements].concat().distinct(),
                    arguments: [&call.arguments[..], std::slice::from_ref(&choice.node)].concat(),
                })
            });
            calls = longer.collect::<Vec<_>>().distinct();
        }
        Ok(calls)
    }
    /// The result of a function that takes a list, for each combination of its arguments.
    pub(super) fn call(
        &mut self,
        function: &Iri<String>,
        arguments: &[Box<Expression>],
    ) -> Evaluated<Vec<Choice>> {
        let part = PartName::Function(function.clone());
        let known = self.known;
        let body = known.body(function);
        let mut results = Vec::new();
        for Call {
            elements,
            arguments,
        } in self.combinations(&part, arguments)?
        {
            self.enter(function, &elements, &arguments)?;
            let around = std::mem::replace(&mut self.arguments, arguments);
            // It is not evaluated without its arguments.
            let conditions = std::slice::from_ref(&elements);
            let nodes = self.under(conditions, |evaluation| evaluation.body(&part, body));
            self.arguments = around;
            let nodes = nodes?;
            self.refuse_too_many(results.len() + nodes.len())?;
            results.extend(nodes.into_iter().map(|choice| Choice {
                elements: [&elements[..], &choice.elements].concat().distinct(),
                node: choice.node,
            }));
        }
        Ok(results.distinct())
    }
    /// What the body of a function gives for the arguments that it has now.
    fn body(&mut self, part: &PartName, body: &Expression) -> Evaluated<Vec<Choice>> {
        let call = BodyCall {
            function: part.clone(),
            arguments: self.arguments.clone(),
            is_checked: self.is_checked,
            is_conditional: self.is_conditional,
        };
        if let Some(known) = self.calls.known.get(&call) {
            self.checks.extend(known.checks.iter().cloned());
            let nodes = known.nodes.clone();
            self.refuse_too_many(self.checks.len())?;
            return Ok(nodes);
        }
        self.evaluates(part.as_str(), body)?;
        let (since, makers) = (self.checks.len(), self.calls.makers);
        let nodes = self.nodes(body)?;
        // It is a result only if there is no other one.
        self.check(part, body, &nodes, EvaluationFailure::SeveralValues)?;
        if self.calls.makers == makers {
            let known = Body {
                nodes: nodes.clone(),
                checks: self.checks[since..].to_vec(),
            };
            self.calls.known.insert(call, known);
        }
        Ok(nodes)
    }
    /// The body of a function is evaluated, and all of them together can be too much.
    pub(super) fn evaluates(&mut self, function: &str, body: &Expression) -> Evaluated<()> {
        self.calls.parts = self.calls.parts.saturating_add(body.node_count());
        if self.calls.parts > Self::CALLED {
            return Err(self.rule.error(function, ShapeProblem::TooLarge));
        }
        Ok(())
    }
    /// The body of a function has these arguments now, and their patterns can be too many.
    pub(super) fn enter(
        &mut self,
        function: &Iri<String>,
        elements: &[RuleElement],
        arguments: &[TermPattern],
    ) -> Evaluated<()> {
        if elements.len() > RuleLimits::standard().body_elements() {
            return Err(self.rule.error(function.as_str(), ShapeProblem::TooLarge));
        }
        for argument in arguments {
            if let TermPattern::Variable(variable) = argument {
                self.bound.insert(variable.clone());
            }
        }
        Ok(())
    }
    /// The node that is an argument of the function around it. `None` if there are not so many.
    pub(super) fn argument(&self, key: &ArgumentKey<Term, Iri<String>>) -> Option<&TermPattern> {
        let ArgumentKey::Position(Term::Literal(position)) = key else {
            return None;
        };
        let position = position.lexical().trim();
        let position = position.strip_prefix('-').map_or(Ok(position), |number| {
            // This is a zero, too.
            let is_zero = number.bytes().all(|digit| digit == b'0');
            is_zero.then_some(number).ok_or(())
        });
        self.arguments.get(position.ok()?.parse::<usize>().ok()?)
    }
    /// The term, if the argument is the same for every graph and focus node.
    pub(super) fn constant_argument(&self, key: &ArgumentKey<Term, Iri<String>>) -> Option<Term> {
        match self.argument(key)? {
            TermPattern::Iri(iri) => Some(Term::Iri(iri.clone())),
            TermPattern::Literal(literal) => Some(Term::Literal(literal.clone())),
            _ => None,
        }
    }
}
