//! How the premises of a rule are read, one after the other.
use super::{restated::Restatement, table::Table};
use crate::{
    cli::id::Id,
    reasoning::program::{Atom, Relation, Rule, Slot},
};
use std::cmp::Reverse;

impl Slot<Id> {
    pub(super) fn value(&self, bindings: &[Id]) -> Id {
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
        let mut fields = self.constants().into_iter().zip(head.constants());
        head.relation == Relation::Triple
            && fields.all(|pair| !matches!(pair, (Some(a), Some(b)) if a != b))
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
    /// Matches to leave out after this step.
    // bounded: the premises of one finite rule.
    pub restated: Vec<Restatement>,
}
impl Step {
    fn new(premise: usize, atom: &Atom<Id>, known: &mut [bool]) -> Self {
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
            restated: Vec::new(),
        }
    }
    pub fn pattern(&self, bindings: &[Id]) -> [Option<Id>; 3] {
        let field = |field: usize| self.bound[field].then(|| self.slots[field].value(bindings));
        std::array::from_fn(field)
    }
    /// Whether a row with the right bound terms matches.
    pub fn admits(&self, row: &[Id; 3]) -> bool {
        self.equal.iter().all(|[a, b]| row[*a] == row[*b])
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
        if self.restated.iter().any(|one| one.holds(bindings)) {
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
    pub fn new(atom: &Atom<Id>, last: &Step) -> Self {
        Self(atom.fields().each_ref().map(|slot| match slot {
            Slot::Constant(id) => Source::Constant(*id),
            Slot::Variable(variable) => {
                let field = last.slots.iter().position(|other| other == slot);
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
    /// The premises in the order in which they are read, from the driving one.
    /// Next comes the premise with the most bound terms; of equals, the smallest.
    pub(super) fn steps(&self, driving: usize, rows: &[u64]) -> Vec<Step> {
        let order = self.order(driving, |premise, known| {
            (Reverse(self.premises[premise].bound(known)), rows[premise])
        });
        let mut known = vec![false; self.variables];
        let steps = order.into_iter();
        let mut steps: Vec<_> = steps
            .map(|premise| Step::new(premise, &self.premises[premise], &mut known))
            .collect();
        Restatement::assign(self, &mut steps);
        steps
    }
}
