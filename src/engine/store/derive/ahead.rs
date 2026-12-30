//! Values that a join calculates before it reads the premise that has them.
//!
//! In `x p a, SET(k = f(a)), k q b` no pattern has a variable of the one before it. If the value
//! were calculated once both are read, each match of the first would read all rows of the
//! second. It is calculated before the second, which is then a lookup.
use crate::{
    engine::id::Id,
    expressions::{Expression, Function},
    reasoning::program::{Atom, Calculation, Rule, Slot},
};
use std::borrow::Cow;

/// A calculation that gives a value to a variable of a later premise, or to one that another
/// such calculation reads.
pub(super) struct Advanced {
    /// Its place among the calculations of the rule.
    pub place: usize,
    pub variable: usize,
    /// It sets the variable. In the rule it can be a test of the value that a premise gave.
    pub calculation: Calculation<Id>,
}

impl Calculation<Id> {
    /// The variable that this gives a value, or that has to be equal to one, and the value. The
    /// value is known, and the variable is not. A test cannot give a value to a variable that a
    /// `SET` has: that has to be compared with what the `SET` calculates.
    fn gives(
        &self,
        known: &[bool],
        is_set: &[bool],
    ) -> Option<(usize, Cow<'_, Expression<Slot<Id>>>)> {
        let is_open = |variable: usize| !known[variable];
        match self {
            Self::Meet(Slot::Variable(variable), _) if is_set[*variable] => None,
            Self::Set(variable, value) | Self::Meet(Slot::Variable(variable), value) => {
                let mut is_known = is_open(*variable);
                value.visit(&mut |slot| is_known &= slot.is_known(known));
                is_known.then_some((*variable, Cow::Borrowed(value)))
            }
            Self::Keep(_) => {
                let [left, right] = self.same_term()?;
                let (open, value) = match (left.is_known(known), right.is_known(known)) {
                    (false, true) => (left, right),
                    (true, false) => (right, left),
                    _ => return None,
                };
                let Slot::Variable(variable) = open else {
                    return None;
                };
                if is_set[*variable] {
                    return None;
                }
                Some((*variable, Cow::Owned(Expression::Operand(*value))))
            }
            Self::Meet(Slot::Constant(_), _) => None,
        }
    }
    /// Both sides of a test that two slots have the same term.
    fn same_term(&self) -> Option<[&Slot<Id>; 2]> {
        let Self::Keep(Expression::Call(Function::SameTerm, parts)) = self else {
            return None;
        };
        match parts.as_slice() {
            [Expression::Operand(left), Expression::Operand(right)] => Some([left, right]),
            _ => None,
        }
    }
    /// Whether this can give a value to a variable of a premise.
    pub(super) fn can_advance(&self) -> bool {
        matches!(self, Self::Meet(Slot::Variable(_), _)) || self.same_term().is_some()
    }
}
/// What a rule can calculate when some variables have their values.
pub(super) struct Ahead<'a> {
    /// Those variables, and the ones that would then have a value too.
    pub known: Cow<'a, [bool]>,
    /// In the order of the rule, so that each comes after those that it reads.
    // bounded: the calculations of one finite rule.
    all: Vec<Advanced>,
}
impl<'a> Ahead<'a> {
    pub fn new(rule: &Rule<Id>, known: &'a [bool]) -> Self {
        let mut known = Cow::Borrowed(known);
        let mut is_set = vec![false; known.len()];
        for calculation in &rule.calculations {
            if let Calculation::Set(variable, _) = calculation {
                is_set[*variable] = true;
            }
        }
        let mut all = Vec::new();
        for (place, calculation) in rule.calculations.iter().enumerate() {
            if let Some((variable, value)) = calculation.gives(&known, &is_set) {
                let calculation = Calculation::Set(variable, value.into_owned());
                known.to_mut()[variable] = true;
                all.push(Advanced {
                    place,
                    variable,
                    calculation,
                });
            }
        }
        Self { known, all }
    }
    /// Nothing is calculated before every premise is read.
    pub const fn none(known: &'a [bool]) -> Self {
        Self {
            known: Cow::Borrowed(known),
            all: Vec::new(),
        }
    }
    /// Those that a premise needs, so that all it can have of these values is known.
    pub fn needed_by(self, premise: &Atom<Id>) -> Vec<Advanced> {
        let mut wanted = vec![false; self.known.len()];
        premise.learn(&mut wanted);
        // bounded: as `all`.
        let mut needed = Vec::new();
        for advanced in self.all.into_iter().rev() {
            if wanted[advanced.variable] {
                advanced.calculation.expression().visit(&mut |slot| {
                    if let Slot::Variable(variable) = slot {
                        wanted[*variable] = true;
                    }
                });
                needed.push(advanced);
            }
        }
        needed.reverse();
        needed
    }
}
impl Rule<Id> {
    /// How many calculations a plan leaves until every premise is read, although they could
    /// give a value to one of them.
    pub(super) fn left_by(&self, advanced: usize) -> usize {
        let open = self.calculations.iter().filter(|one| one.can_advance());
        open.count().saturating_sub(advanced)
    }
}
