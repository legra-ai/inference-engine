//! How the premises of a rule are read, one after the other.
use super::{
    super::{key::Order, run::Copied},
    ahead::{Advanced, Ahead},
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
    /// What to calculate before the premise is read, as it has these values.
    // bounded: the calculations of one finite rule.
    pub ahead: Vec<Advanced>,
    /// Whether no value that is known limits its rows, so that each match reads all of them.
    pub is_apart: bool,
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
        let is_apart = !atom.is_joined(known);
        atom.learn(known);
        Self {
            premise,
            slots,
            bound,
            equal,
            only_rdf: rule.only_rdf && atom.relation == Relation::Triple,
            ahead: Vec::new(),
            is_apart,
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

/// What is known about the rows that a premise can match.
#[derive(Clone, Copy)]
pub(super) struct Size {
    pub rows: u64,
    /// About how many of them have the same value, for a column of a wide relation.
    pub alike: u64,
}
impl Size {
    /// So many rows are worth a look at the values.
    pub const LARGE: u64 = 256;

    pub const fn of(rows: u64) -> Self {
        Self { rows, alike: 1 }
    }
}

impl Rule<Id> {
    /// Whether the premise is about one column of a wide row, and others are about its other
    /// columns.
    pub(super) fn has_other_columns(&self, premise: usize) -> bool {
        self.premises[premise].relation == Relation::TripleTerm
            && self.columns_beside(premise).next().is_some()
    }
    /// Whether the premise is a column of a wide row that is known. It has one value, while
    /// another premise with as many known terms can have any number of rows.
    fn is_in_known_row(&self, premise: usize, known: &[bool]) -> bool {
        let row = self.premises[premise].slots.first();
        row.is_some_and(|row| row.is_known(known)) && self.has_other_columns(premise)
    }
    /// The other premises about the same wide row.
    fn columns_beside(&self, premise: usize) -> impl Iterator<Item = usize> {
        let row = &self.premises[premise].fields::<3>()[0];
        (0..self.premises.len()).filter(move |other| {
            let atom = &self.premises[*other];
            *other != premise
                && atom.relation == Relation::TripleTerm
                && atom.fields::<3>()[0] == *row
        })
    }
    /// The same premise, or another column of the same row whose value is known too and leaves
    /// fewer rows.
    fn narrowest(&self, premise: usize, sizes: &[Size], known: &[bool]) -> usize {
        let is_open = |premise: usize| {
            let [row, _, value] = self.premises[premise].fields::<3>();
            !row.is_known(known) && value.is_known(known)
        };
        if self.premises[premise].relation != Relation::TripleTerm || !is_open(premise) {
            return premise;
        }
        let others = self.columns_beside(premise).filter(|other| is_open(*other));
        let all = std::iter::once(premise).chain(others);
        all.min_by_key(|one| sizes[*one].alike).unwrap_or(premise)
    }
    /// Whether a match is useless if its conclusion is this premise, and can be such a match.
    pub(super) fn can_restate(&self, premise: &Atom<Id>) -> bool {
        !self.restates && premise.is_restated_by(&self.head)
    }
    /// The premises in the order in which they are read, from the driving one.
    /// Next comes the premise with the most bound terms; of equals, a column of a
    /// wide row that is known, and then the smallest. One that has nothing to do with those before
    /// it waits, as each match would read all its rows.
    /// What can be calculated before a premise is known for it.
    pub(super) fn steps(&self, driving: usize, sizes: &[Size]) -> Vec<Step> {
        self.steps_after(&[driving], sizes, true)
    }
    /// For each step that calculates something before it, the steps of a match for which that
    /// cannot be done. The premises before it are read already. Those after it come in the best
    /// order for a rule that calculates everything at the end.
    pub(super) fn steps_without_ahead(&self, steps: &[Step], sizes: &[Size]) -> Vec<Vec<Step>> {
        // bounded: the premises of one finite rule.
        let order: Vec<_> = steps.iter().map(|step| step.premise).collect();
        let places = (0..steps.len()).filter(|place| !steps[*place].ahead.is_empty());
        places
            .map(|place| self.steps_after(&order[..place], sizes, false))
            .collect()
    }
    /// The order that starts with some premises, with or without values calculated ahead.
    fn steps_after(&self, first: &[usize], sizes: &[Size], calculates: bool) -> Vec<Step> {
        let mut known = vec![false; self.variables];
        let step = |premise: &usize| Step::new(self, *premise, &mut known);
        let mut steps: Vec<_> = first.iter().map(step).collect();
        // bounded: the premises of one finite rule.
        let mut left: Vec<_> = (0..sizes.len())
            .filter(|one| !first.contains(one))
            .collect();
        loop {
            let ahead = if calculates {
                Ahead::new(self, &known)
            } else {
                Ahead::none(&known)
            };
            let best = left.iter().enumerate().min_by_key(|(_, premise)| {
                let atom = &self.premises[**premise];
                let is_apart = !atom.is_joined(&ahead.known);
                let is_open = !self.is_in_known_row(**premise, &ahead.known);
                let bound = Reverse(atom.bound(&ahead.known));
                (is_apart, bound, is_open, sizes[**premise].rows)
            });
            let Some((place, _)) = best else {
                break;
            };
            let premise = self.narrowest(left[place], sizes, &ahead.known);
            left.retain(|other| *other != premise);
            let needed = ahead.needed_by(&self.premises[premise]);
            for advanced in &needed {
                known[advanced.variable] = true;
            }
            steps.push(Step {
                ahead: needed,
                ..Step::new(self, premise, &mut known)
            });
        }
        Restatement::assign(self, &mut steps);
        steps
    }
    /// The steps from the premise with the fewest rows, whether these are new or not.
    ///
    /// A calculation goes one way only, so a rule that has some can need another start. A step
    /// that reads all rows for each match is the worst. The next worst is a value that is
    /// compared after both sides are read, but to avoid that is not worth many more rows.
    pub(super) fn best_steps(&self, sizes: &[Size]) -> Option<Vec<Step>> {
        /// How many times as many rows a better start may have.
        const MORE: u64 = 8;
        let fewest = (0..sizes.len()).min_by_key(|premise| sizes[*premise].rows)?;
        if self.left_by(0) == 0 {
            return Some(self.steps(fewest, sizes));
        }
        let plans = (0..sizes.len()).map(|first| {
            let steps = self.steps(first, sizes);
            let apart = steps[1..].iter().filter(|step| step.is_apart).count();
            let advanced = steps.iter().flat_map(|step| &step.ahead);
            let advanced = advanced.filter(|one| self.calculations[one.place].can_advance());
            (
                apart,
                self.left_by(advanced.count()),
                sizes[first].rows,
                steps,
            )
        });
        // bounded: one for each premise of a finite rule.
        let mut plans: Vec<_> = plans.collect();
        let apart = plans.iter().map(|plan| plan.0).min()?;
        plans.retain(|plan| plan.0 == apart);
        let fewest = plans.iter().map(|plan| plan.2).min()?;
        plans.retain(|plan| plan.2 <= fewest.saturating_mul(MORE));
        let best = plans.into_iter().min_by_key(|plan| (plan.1, plan.2));
        best.map(|(.., steps)| steps)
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
