//! Calls of functions that the shapes graph makes of node expressions.
//!
//! A function that takes a list has its arguments before its body: each is one node, also if the
//! body has it twice or not at all. The reader puts the body of the other ones in their place.
use super::{
    checks::PartName,
    choice::Choice,
    evaluation::{Evaluated, Evaluation},
};
use crate::shacl::{
    EvaluationFailure, ShapeProblem, UnsupportedCase, expression::Expression, vocabulary as v,
};
use crate::sparql_rl::{RuleElement, RuleLimits, TermPattern};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use shacl_structural_model::ArgumentKey;

/// What the arguments of a function can be together.
#[derive(Default)]
pub(super) struct Call {
    // bounded: by the size of one expression, as the other one.
    pub elements: Vec<RuleElement>,
    pub arguments: Vec<TermPattern>,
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
                    elements: [&call.elements[..], &choice.elements].concat(),
                    arguments: [&call.arguments[..], std::slice::from_ref(&choice.node)].concat(),
                })
            });
            calls = longer.collect();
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
            self.called = self.called.saturating_add(body.node_count());
            if self.called > Self::CALLED || elements.len() > RuleLimits::standard().body_elements()
            {
                return Err(self.rule.error(function.as_str(), ShapeProblem::TooLarge));
            }
            for argument in &arguments {
                if let TermPattern::Variable(variable) = argument {
                    self.bound.insert(variable.clone());
                }
            }
            let around = std::mem::replace(&mut self.arguments, arguments);
            // It is not evaluated without its arguments.
            let nodes = self.under(std::slice::from_ref(&elements), |evaluation| {
                let nodes = evaluation.nodes(body)?;
                // It is a result only if there is no other one.
                evaluation.check(&part, body, &nodes, EvaluationFailure::SeveralValues)?;
                Ok(nodes)
            });
            self.arguments = around;
            let nodes = nodes?;
            self.refuse_too_many(results.len() + nodes.len())?;
            results.extend(nodes.into_iter().map(|choice| Choice {
                elements: [&elements[..], &choice.elements].concat(),
                node: choice.node,
            }));
        }
        Ok(results)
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
    /// A path of no steps starts from it, or it is counted for, but no statement has to have it.
    pub(super) fn refuse_new_starts(&self, elements: &[RuleElement]) -> Evaluated<()> {
        let is_new = |element: &RuleElement| match &element.element {
            crate::sparql_rl::Element::Path(path) if path.pattern.path.can_be_empty() => {
                matches!(&path.pattern.subject, TermPattern::Variable(start)
                    if self.bound.contains(start))
            }
            _ => false,
        };
        match elements.iter().any(is_new) {
            true => self.unsupported_case(v::COUNT, UnsupportedCase::CalculatedStart),
            false => Ok(()),
        }
    }
}
