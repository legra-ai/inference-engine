use super::super::{
    plan::Constant,
    plan_construct::Naming,
    plan_grouping::Grouping,
    slot::{Slot, Slots},
    unsupported::{Construct, UnsupportedQuery},
};
use crate::expressions::Places;
use crate::sparql_syntax::{BlankNode, Position, TermPattern, Variable};
use iri_rfc3987::Iri;
use rdf_structural_model::{Subject, Term, Triple};
use std::collections::HashMap;

pub(super) type Translated<T> = Result<T, UnsupportedQuery>;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum Name {
    Variable(Variable),
    BlankNode(BlankNode),
    /// Between two steps of a path that stand for patterns of their own.
    Between(u16),
    /// For a triple term, a part of an expression, or a node that a path does not give away.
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
    /// The rule that new terms belong to, and the numbers of what makes them.
    pub rule: usize,
    pub made: Places,
    /// Whether the statements of the input have a name, as they have for rules, and whether the
    /// query uses it.
    pub has_base: bool,
    pub reads_input: bool,
    /// What new terms belong to, until the solutions become others. The variable of a `BIND`
    /// makes no other solution, so that `BNODE` of a text gives the same node after it. Neither
    /// do braces around the first part of a group, nor `SELECT` without groups.
    pub same_solution: Option<Naming>,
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
    pub fn between(&mut self) -> Slot {
        let number = u16::try_from(self.slots.len()).unwrap_or(u16::MAX);
        self.slot(Name::Between(number))
    }
    /// The variables that SPARQL has in the place of the text. These are also blank nodes, and
    /// nodes between two steps of a path (SPARQL 1.2, 18.3.2.2 and 18.3.2.5).
    pub fn of_solutions(&self) -> impl Iterator<Item = Slot> {
        let own = self.slots.iter();
        own.filter(|(name, _)| !matches!(name, Name::Made(_)))
            .map(|(_, slot)| *slot)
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
