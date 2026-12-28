use super::super::{
    plan::Constant,
    plan_grouping::Grouping,
    slot::{Slot, Slots},
    unsupported::{Construct, UnsupportedQuery},
};
use crate::sparql_syntax::{BlankNode, Position, TermPattern, Variable};
use iri_rfc3987::Iri;
use rdf_structural_model::{Subject, Term, Triple};
use std::collections::HashMap;

pub(super) type Translated<T> = Result<T, UnsupportedQuery>;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum Name {
    Variable(Variable),
    BlankNode(BlankNode),
    /// Between the steps of a path, for a triple term, or for a part of an expression.
    Made(u16),
}

/// The groups of a query while its expressions are read.
#[derive(Debug)]
pub(super) struct Collected {
    pub grouping: Grouping,
    /// The variables of the pattern.
    pub pattern: Slots,
    /// Those that have one value for each group.
    pub single: Slots,
}
/// The names and terms of a query while it is translated.
#[derive(Debug, Default)]
pub(super) struct Names {
    // bounded: by the text of one query, as the rest.
    slots: HashMap<Name, Slot>,
    pub terms: Vec<Term>,
    pub properties: Vec<Iri<String>>,
    /// Those of calculated values.
    pub datatypes: Vec<&'static str>,
    /// Those that can have a value in the solution that an `EXISTS` is about. `BIND` in it
    /// cannot give them one.
    pub outside: Slots,
    /// Those of the solutions before an `OPTIONAL`, whose filters can read them.
    pub outer: Slots,
    /// Those that have a value from outside of the query.
    pub given: Slots,
    /// The columns of the starts.
    pub columns: Slots,
    /// The rule that new terms belong to, and how many expressions for them there are.
    pub rule: usize,
    pub made: usize,
    /// What the aggregates of a query are put into, while its expressions are read.
    pub collected: Option<Collected>,
}
impl Names {
    fn slot(&mut self, name: Name) -> Slot {
        // A text has fewer names than characters, which has a limit of its own.
        let next = Slot::Variable(u16::try_from(self.slots.len()).unwrap_or(u16::MAX));
        *self.slots.entry(name).or_insert(next)
    }
    pub fn variable(&mut self, variable: &Variable) -> Slot {
        self.slot(Name::Variable(variable.clone()))
    }
    pub fn blank_node(&mut self, node: &BlankNode) -> Slot {
        self.slot(Name::BlankNode(node.clone()))
    }
    pub fn fresh(&mut self) -> Slot {
        let number = u16::try_from(self.slots.len()).unwrap_or(u16::MAX);
        self.slot(Name::Made(number))
    }
    /// The variables that the query has itself.
    pub fn variables(&self) -> impl Iterator<Item = (&Variable, Slot)> {
        self.slots.iter().filter_map(|(name, slot)| match name {
            Name::Variable(variable) => Some((variable, *slot)),
            _ => None,
        })
    }
    pub fn has_room(&self) -> bool {
        self.slots.len() < usize::from(u16::MAX)
    }
    /// The variable that `BIND` or `AS` gives a value to.
    pub fn assigned(&mut self, position: Position, variable: &Variable) -> Translated<Slot> {
        let slot = self.variable(variable);
        match self.outside.contains(&slot) {
            true => Err(UnsupportedQuery {
                position,
                construct: Construct::BoundOutside(variable.to_string()),
            }),
            false => Ok(slot),
        }
    }
    pub fn constant(&mut self, term: Term) -> Constant {
        let known = self.terms.iter().position(|known| *known == term);
        Constant(known.unwrap_or_else(|| {
            self.terms.push(term);
            self.terms.len() - 1
        }))
    }
    pub fn property(&mut self, property: &Iri<String>) {
        if !self.properties.contains(property) {
            self.properties.push(property.clone());
        }
    }
}
impl TermPattern {
    /// The term, if there is nothing open in it and RDF has it.
    pub(crate) fn ground(&self) -> Option<Term> {
        Some(match self {
            Self::Iri(iri) => Term::Iri(iri.clone()),
            Self::Literal(literal) => Term::Literal(literal.clone()),
            Self::Variable(_) | Self::BlankNode(_) => return None,
            Self::Triple(triple) => {
                let subject = Subject::try_from(triple.subject.ground()?).ok()?;
                let Term::Iri(predicate) = Self::from(triple.predicate.clone()).ground()? else {
                    return None;
                };
                let object = triple.object.ground()?;
                Term::Triple(Box::new(Triple::new(subject, predicate, object)))
            }
        })
    }
}
