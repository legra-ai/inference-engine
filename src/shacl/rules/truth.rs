//! When a condition of an expression is true.
use super::{
    choice::Choice,
    evaluation::{Evaluated, Evaluation, Form},
};
use crate::shacl::{UnsupportedCase, expression::Expression, vocabulary as v};
use crate::sparql_rl::{Element, RuleElement, TermPattern, Variable};
use rdf_structural_model::Term;
use shacl_structural_model::Aggregate;
use std::collections::HashMap;

/// When a condition is true, and when it is not.
pub(super) struct Truth {
    /// One of these patterns has a match.
    // bounded: `Evaluation::most`.
    pub holds: Vec<Vec<RuleElement>>,
    /// One of these has a match.
    // bounded: `Evaluation::most`.
    pub fails: Vec<Vec<RuleElement>>,
}
impl Evaluation<'_> {
    /// When a condition is true, and when it is not.
    pub(super) fn cases(
        &mut self,
        condition: &Expression,
    ) -> Evaluated<[Vec<Vec<RuleElement>>; 2]> {
        let truth = self.truth(condition)?;
        Ok([truth.holds, truth.fails])
    }
    /// When the nodes are exactly `true`.
    pub(super) fn truth(&mut self, condition: &Expression) -> Evaluated<Truth> {
        if let Some(constants) = self.constants(condition) {
            let is_true = Term::Literal(Self::boolean(true));
            return Ok(Truth::known(constants == [is_true]));
        }
        match condition.form() {
            Form::Distinct(inner) => self.truth(inner),
            Form::Exists(input) => self.exists(input),
            Form::Sparql { .. } | Form::CustomList { .. } | Form::Arg(_) => {
                let choices = self.nodes(condition)?;
                let mut truth = Truth {
                    holds: Vec::new(),
                    fails: Vec::new(),
                };
                // Without a node it is not true either.
                let is_there = self.length(condition).is_some()
                    || choices.iter().any(|choice| choice.presence().is_empty());
                if !is_there {
                    truth.fails.push(self.none_of(v::IF, &choices)?);
                }
                for choice in choices {
                    let is_true = Self::same(choice.node, Self::boolean(true).into());
                    let is_not = is_true.clone().negated();
                    let cases = [(&mut truth.holds, is_true), (&mut truth.fails, is_not)];
                    for (all, case) in cases {
                        let case = Element::Filter(case).here();
                        all.push([&choice.elements[..], &[case]].concat());
                    }
                }
                Ok(truth)
            }
            _ => self.unsupported_case(v::IF, UnsupportedCase::Condition),
        }
    }
    /// When an expression gives a node, and when it does not.
    fn exists(&mut self, input: &Expression) -> Evaluated<Truth> {
        if let Form::Aggregate {
            aggregate: Aggregate::Min | Aggregate::Max,
            input,
        } = input.form()
        {
            // There is a smallest node if there is any.
            return self.exists(input);
        }
        if let Some(length) = self.length(input) {
            // It fails if a part does.
            self.nodes(input)?;
            return Ok(Truth::known(length > 0));
        }
        let choices = self.nodes(input)?;
        let fails = self.none_of(v::EXISTS, &choices)?;
        let holds: Vec<_> = choices.iter().map(Choice::presence).collect();
        if holds.iter().any(Vec::is_empty) {
            return Ok(Truth::known(true));
        }
        Ok(Truth {
            fails: vec![fails],
            holds,
        })
    }
    /// What matches if none of these choices gives a node. That cannot be if one always does.
    pub(super) fn none_of(
        &mut self,
        property: &str,
        choices: &[Choice],
    ) -> Evaluated<Vec<RuleElement>> {
        let mut absent = Vec::with_capacity(choices.len());
        for choice in choices {
            for mut presence in choice.presences() {
                if !presence.iter().all(RuleElement::is_plain) {
                    return self.unsupported_case(property, UnsupportedCase::Calculated);
                }
                self.name_anew(&mut presence);
                absent.push(Element::absence(presence).here());
            }
        }
        Ok(absent)
    }
    /// Give the variables of a pattern other names, but for those with a value from outside.
    /// Choices can share some, such as the argument of a function whose body gives several nodes.
    /// Each negation has a scope of its own, and none can have a variable of another one.
    fn name_anew(&mut self, pattern: &mut [RuleElement]) {
        // bounded: by the size of one expression, as the other one.
        let mut names: HashMap<Variable, Variable> = HashMap::new();
        let outside = self.focus.iter().chain(&self.arguments);
        for term in outside {
            if let TermPattern::Variable(variable) = term {
                names.insert(variable.clone(), variable.clone());
            }
        }
        names.insert(Self::value_node(), Self::value_node());
        for element in pattern {
            element.rename(&mut |variable| {
                let name = match names.get(variable) {
                    Some(name) => name.clone(),
                    None => {
                        let name = self.fresh();
                        if self.bound.contains(variable) {
                            self.bound.insert(name.clone());
                        }
                        names.insert(variable.clone(), name.clone());
                        name
                    }
                };
                *variable = name;
            });
        }
    }
}
impl Truth {
    fn known(holds: bool) -> Self {
        Self {
            holds: holds.then(Vec::new).into_iter().collect(),
            fails: (!holds).then(Vec::new).into_iter().collect(),
        }
    }
}
