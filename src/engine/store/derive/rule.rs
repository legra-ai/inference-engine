//! How the premises of a rule are read, one after the other.
use super::{
    super::{key::Order, run::Copied},
    restated::Restatement,
    table::Table,
    triangle::Within,
};
use crate::{
    engine::id::Id,
    reasoning::program::{Atom, Relation, Rule, Slot},
};
use std::cmp::Reverse;

impl Slot<Id> {
    pub(in crate::engine::store) fn value(&self, bindings: &[Id]) -> Id {
        match self {
            Self::Constant(id) => *id,
            Self::Variable(variable) => bindings[*variable],
        }
    }
}
impl Atom<Id> {
    /// The terms that are the same for every match.
    pub(super) fn constants(&self) -> [Option<Id>; 3] {
        self.fields().each_ref().map(|slot| match slot {
            Slot::Constant(id) => Some(*id),
            Slot::Variable(_) => None,
        })
    }
    /// Whether some match can derive this premise again. A contradiction derives nothing.
    pub(super) fn is_restated_by(&self, head: &Self) -> bool {
        if [head.relation, self.relation] != [Relation::Triple; 2] {
            return false;
        }
        let mut fields = self.constants().into_iter().zip(head.constants());
        fields.all(|pair| !matches!(pair, (Some(a), Some(b)) if a != b))
    }
}

/// Reads one premise when the ones before it are bound.
pub(super) struct Step {
    /// Position in the rule.
    pub premise: usize,
    slots: [Slot<Id>; 3],
    bound: [bool; 3],
    /// Fields that have to equal another one of the same row.
    // bounded: two of the three fields.
    equal: Vec<[usize; 2]>,
    /// Whether a row that is not RDF does not match.
    only_rdf: bool,
    /// Matches to leave out after this step.
    // bounded: the premises of one finite rule.
    pub restated: Vec<Restatement>,
    /// What the schema has to have for a match after this step.
    pub within: Option<Within>,
}
impl Step {
    fn new(rule: &Rule<Id>, premise: usize, known: &mut [bool]) -> Self {
        let atom = &rule.premises[premise];
        let slots = *atom.fields();
        let mut equal = Vec::new();
        for (field, slot) in slots.iter().enumerate() {
            let same = |other: &Slot<Id>| matches!(slot, Slot::Variable(_)) && other == slot;
            if let Some(other) = slots[..field].iter().position(same) {
                equal.push([other, field]);
            }
        }
        let bound = slots.each_ref().map(|slot| slot.is_known(known));
        atom.learn(known);
        Self {
            premise,
            slots,
            bound,
            equal,
            only_rdf: rule.only_rdf && atom.relation == Relation::Triple,
            restated: Vec::new(),
            within: None,
        }
    }
    /// The variables of the premise.
    pub fn variables(&self) -> impl Iterator<Item = usize> {
        self.slots.iter().filter_map(|slot| match slot {
            Slot::Variable(variable) => Some(*variable),
            Slot::Constant(_) => None,
        })
    }
    pub fn pattern(&self, bindings: &[Id]) -> [Option<Id>; 3] {
        let field = |field: usize| self.bound[field].then(|| self.slots[field].value(bindings));
        std::array::from_fn(field)
    }
    /// The order that has the rows for a match next to each other.
    pub fn order(&self) -> Order {
        match self.bound {
            // Every order covers three bound terms.
            [true, true, true] => Order::Pos,
            bound => Order::covering(&bound.map(|bound| bound.then_some(Id::MIN))),
        }
    }
    /// The copy of a run in that order, for a predicate that the rule names.
    pub fn copied(&self) -> Copied {
        let order = self.order();
        let predicate = match self.slots[1] {
            Slot::Constant(predicate) if order == Order::Pso => Some(predicate.number()),
            _ => None,
        };
        Copied { order, predicate }
    }
    /// Whether every term is known before the row is read.
    pub fn is_lookup(&self) -> bool {
        self.bound.iter().all(|bound| *bound)
    }
    /// Whether a row with the right bound terms matches.
    pub fn admits(&self, row: &[Id; 3]) -> bool {
        self.equal.iter().all(|[a, b]| row[*a] == row[*b]) && (!self.only_rdf || Id::are_rdf(row))
    }
    /// Add a match with the values of a row that matches for `bindings`, unless it can
    /// only derive one of its own premises.
    pub fn bind(&self, row: &[Id; 3], bindings: &[Id], matches: &mut Table) {
        let bindings = matches.push(bindings);
        for (slot, value) in self.slots.iter().zip(row) {
            if let Slot::Variable(variable) = slot {
                bindings[*variable] = *value;
            }
        }
        let is_open = self
            .within
            .as_ref()
            .is_none_or(|within| within.admits(bindings));
        if !is_open || self.restated.iter().any(|one| one.holds(bindings)) {
            matches.pop();
        }
    }
}

/// Where a term of an atom comes from, once the last premise is read.
#[derive(Clone, Copy)]
enum Source {
    Constant(Id),
    /// A variable that an earlier premise binds.
    Earlier(usize),
    /// A field of the row of the last premise.
    Last(usize),
}
/// Makes the row of an atom from a match without a copy of all its values.
#[derive(Clone, Copy)]
pub(super) struct Projection([Source; 3]);
impl Projection {
    /// Without a last premise, every value is one of an earlier one.
    pub fn new(atom: &Atom<Id>, last: Option<&Step>) -> Self {
        Self(atom.fields().each_ref().map(|slot| match slot {
            Slot::Constant(id) => Source::Constant(*id),
            Slot::Variable(variable) => {
                let field = last.and_then(|last| last.slots.iter().position(|other| other == slot));
                field.map_or(Source::Earlier(*variable), Source::Last)
            }
        }))
    }
    #[inline]
    pub fn row(&self, row: &[Id; 3], earlier: &[Id]) -> [Id; 3] {
        self.0.map(|source| match source {
            Source::Constant(id) => id,
            Source::Earlier(variable) => earlier[variable],
            Source::Last(field) => row[field],
        })
    }
}

impl Rule<Id> {
    /// Whether a match is useless if its conclusion is this premise, and can be such a match.
    pub(super) fn can_restate(&self, premise: &Atom<Id>) -> bool {
        !self.restates && premise.is_restated_by(&self.head)
    }
    /// The premises in the order in which they are read, from the driving one.
    /// Next comes the premise with the most bound terms; of equals, the smallest. One that
    /// has nothing to do with those before it waits, as each match would read all its rows.
    pub(super) fn steps(&self, driving: usize, rows: &[u64]) -> Vec<Step> {
        self.steps_in(&self.order(driving, |premise, known| {
            let atom = &self.premises[premise];
            let is_apart = !atom.is_joined(known);
            (is_apart, Reverse(atom.bound(known)), rows[premise])
        }))
    }
    /// The premises in some order.
    pub(super) fn steps_in(&self, order: &[usize]) -> Vec<Step> {
        let mut known = vec![false; self.variables];
        let mut steps: Vec<_> = order
            .iter()
            .map(|premise| Step::new(self, *premise, &mut known))
            .collect();
        Restatement::assign(self, &mut steps);
        steps
    }
}
