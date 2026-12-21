//! Rules as identifiers, and the order in which their premises are read.
use crate::{
    cli::id::Id,
    reasoning::plan::{Body, Clause, Slot, VARIABLES},
};
use rdf_reasoning::RuleId;

/// The values of the variables of a rule, as far as they are known.
pub(super) type Bindings = [Id; VARIABLES];

#[derive(Clone, Copy, Debug)]
pub(in crate::cli::store) enum Operand {
    Constant(Id),
    Variable(usize),
}
impl Operand {
    fn value(self, bindings: &Bindings) -> Id {
        match self {
            Self::Constant(id) => id,
            Self::Variable(index) => bindings[index],
        }
    }
    fn is_known(self, known: &[usize]) -> bool {
        match self {
            Self::Constant(_) => true,
            Self::Variable(index) => known.contains(&index),
        }
    }
}
/// One pattern of a rule.
#[derive(Clone, Copy, Debug)]
pub(in crate::cli::store) struct Atom(pub [Operand; 3]);
impl Atom {
    pub fn row(&self, bindings: &Bindings) -> [Id; 3] {
        self.0.map(|operand| operand.value(bindings))
    }
    /// The terms that are the same for every binding.
    pub fn constants(&self) -> [Option<Id>; 3] {
        self.0.map(|operand| match operand {
            Operand::Constant(id) => Some(id),
            Operand::Variable(_) => None,
        })
    }
}

/// Reads one premise when the ones before it are bound.
pub(super) struct Step {
    /// Position in the rule.
    pub premise: usize,
    atom: Atom,
    bound: [bool; 3],
    /// Fields that have to equal another one of the same row.
    // bounded: two of the three fields.
    equal: Vec<[usize; 2]>,
}
impl Step {
    fn new(premise: usize, atom: Atom, known: &mut Vec<usize>) -> Self {
        let bound = atom.0.map(|operand| operand.is_known(known));
        let mut equal = Vec::new();
        for (field, operand) in atom.0.iter().enumerate() {
            let Operand::Variable(index) = operand else {
                continue;
            };
            let same = |other: &Operand| matches!(other, Operand::Variable(i) if i == index);
            if let Some(other) = atom.0[..field].iter().position(same) {
                equal.push([other, field]);
            }
            known.push(*index);
        }
        Self {
            premise,
            atom,
            bound,
            equal,
        }
    }
    pub fn pattern(&self, bindings: &Bindings) -> [Option<Id>; 3] {
        let row = self.atom.row(bindings);
        std::array::from_fn(|field| self.bound[field].then_some(row[field]))
    }
    pub fn constants(&self) -> [Option<Id>; 3] {
        self.atom.constants()
    }
    /// Take the values of a row that matches the pattern.
    pub fn bind(&self, row: &[Id; 3], bindings: &mut Bindings) -> bool {
        if self.equal.iter().any(|[a, b]| row[*a] != row[*b]) {
            return false;
        }
        for (operand, value) in self.atom.0.iter().zip(row) {
            if let Operand::Variable(index) = operand {
                bindings[*index] = *value;
            }
        }
        true
    }
}

/// A rule with any number of premises, as identifiers.
#[derive(Clone, Debug)]
pub(in crate::cli::store) struct Rule {
    /// Which shared rule this is; proofs name it.
    pub id: Option<RuleId>,
    pub head: Atom,
    // bounded: the premises of one finite rule.
    pub body: Vec<Atom>,
}
impl Rule {
    pub fn compiled(clause: &Clause<Id>) -> Self {
        let atom = |slots: &[Slot<Id>; 3]| {
            Atom(std::array::from_fn(|field| match &slots[field] {
                Slot::Constant(id) => Operand::Constant(*id),
                Slot::Variable(index) => Operand::Variable(*index),
            }))
        };
        Self {
            id: Some(clause.id),
            head: atom(&clause.head.0),
            body: match &clause.body {
                Body::One(first) => vec![atom(&first.0)],
                Body::Two([first, second]) => vec![atom(&first.0), atom(&second.0)],
            },
        }
    }
    /// The premises in the order in which they are read, from the driving one.
    /// Next comes the premise with the most bound terms; of equals, the smallest.
    pub(super) fn steps(&self, driving: usize, rows: &[u64]) -> Vec<Step> {
        let mut known = Vec::new();
        let mut steps = vec![Step::new(driving, self.body[driving], &mut known)];
        let mut left: Vec<_> = (0..self.body.len()).filter(|i| *i != driving).collect();
        while !left.is_empty() {
            let rank = |premise: usize| {
                let atom = &self.body[premise];
                let bound = atom.0.iter().filter(|operand| operand.is_known(&known));
                (std::cmp::Reverse(bound.count()), rows[premise])
            };
            let best = (0..left.len()).min_by_key(|i| rank(left[*i]));
            let premise = left.remove(best.expect("a premise is left"));
            steps.push(Step::new(premise, self.body[premise], &mut known));
        }
        steps
    }
}
