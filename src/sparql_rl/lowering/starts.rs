//! Which end of a path has a value, and what gives it that.
use super::conjunction::{Conjunction, Outside};
use crate::reasoning::CONFORMING;
use crate::sparql_rl::{Element, RuleElement};
use datalog_structural_model::{Literal, Term, VariableSymbol};
use std::collections::HashSet;

/// How much is known about an end of a path, from the best one to start from.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Known {
    Constant,
    Variable,
    Nothing,
}

impl Conjunction {
    pub fn has_path(elements: &[RuleElement]) -> bool {
        let mut elements = elements.iter();
        elements.any(|part| matches!(part.element, Element::Path(_)))
    }
    /// Let paths start from what the body around this one gives its variables, or only the ones
    /// that are `keys`.
    pub fn starts_in(&mut self, outside: &Self, keys: Option<&[VariableSymbol]>) {
        self.outside = Some(Box::new(Outside {
            body: outside.clone(),
            keys: keys.map(<[_]>::to_vec),
        }));
    }
    pub fn known(&self, end: &Term) -> Known {
        let Term::Variable(variable) = end else {
            return Known::Constant;
        };
        let outside = self.outside.as_ref();
        match self.is_bound(variable) || outside.is_some_and(|outside| outside.gives(variable)) {
            true => Known::Variable,
            false => Known::Nothing,
        }
    }
    /// The part of the body that gives a variable its values. It can give more of them than the
    /// whole body, which the rule itself then leaves out.
    pub fn values_of(&self, variable: &VariableSymbol) -> Vec<Literal> {
        // bounded: variables that one rule names.
        let mut joined = HashSet::from([variable]);
        // bounded: as the body.
        let mut is_used = vec![false; self.literals.len()];
        let mut is_changed = !self.is_calculated(variable);
        while std::mem::take(&mut is_changed) {
            for (literal, is_used) in self.literals.iter().zip(&mut is_used) {
                // The nodes that conform change with each step.
                if let Literal::Positive(atom) = literal
                    && !*is_used
                    && !atom.predicate.as_str().starts_with(CONFORMING)
                {
                    let mut variables = Vec::new();
                    atom.visit_variables(&mut |one| variables.push(one));
                    if variables.iter().any(|one| joined.contains(one)) {
                        joined.extend(variables);
                        (*is_used, is_changed) = (true, true);
                    }
                }
            }
        }
        if !is_used.contains(&true) {
            // It is calculated, and that can need everything.
            return self.literals.clone();
        }
        let used = self.literals.iter().zip(is_used);
        let used = used.filter(|(literal, is_used)| match literal {
            Literal::Filter(filter) => filter
                .variables()
                .iter()
                .all(|one| joined.contains(one) && !self.is_calculated(one)),
            _ => *is_used,
        });
        used.map(|(literal, _)| literal.clone()).collect()
    }
}
impl Outside {
    pub fn gives(&self, variable: &VariableSymbol) -> bool {
        self.body.is_bound(variable) && self.keys.as_ref().is_none_or(|k| k.contains(variable))
    }
}
