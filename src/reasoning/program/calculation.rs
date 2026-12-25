//! What a rule calculates once its premises have matched.
use super::{Rule, Slot};
use crate::expressions::{Comparison, Expression};

/// One step of a rule, for each match of its premises. A match stays only if the expression
/// has a value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Calculation<T> {
    /// The match stays if this is true.
    Keep(Expression<Slot<T>>),
    /// The variable gets this value.
    Set(usize, Expression<Slot<T>>),
    /// The match stays if this is exactly the value of the slot, which is known before.
    Meet(Slot<T>, Expression<Slot<T>>),
}
impl<T> Calculation<T> {
    pub const fn expression(&self) -> &Expression<Slot<T>> {
        match self {
            Self::Keep(expression) | Self::Set(_, expression) | Self::Meet(_, expression) => {
                expression
            }
        }
    }
    pub(super) const fn expression_mut(&mut self) -> &mut Expression<Slot<T>> {
        match self {
            Self::Keep(expression) | Self::Set(_, expression) | Self::Meet(_, expression) => {
                expression
            }
        }
    }
    #[cfg(feature = "engine")]
    pub const fn makes_terms(&self) -> bool {
        !matches!(self, Self::Keep(_))
    }
    /// The same step with other slots.
    pub fn map<U>(&self, slot: &mut impl FnMut(&Slot<T>) -> Slot<U>) -> Calculation<U> {
        match self {
            Self::Keep(expression) => Calculation::Keep(expression.map(slot)),
            Self::Set(variable, expression) => {
                let expression = expression.map(slot);
                match slot(&Slot::Variable(*variable)) {
                    Slot::Variable(variable) => Calculation::Set(variable, expression),
                    known @ Slot::Constant(_) => Calculation::Meet(known, expression),
                }
            }
            Self::Meet(known, expression) => {
                let expression = expression.map(slot);
                Calculation::Meet(slot(known), expression)
            }
        }
    }
    /// The same step if the value of the variable is known before.
    pub fn with_known(self, is_known: impl Fn(usize) -> bool) -> Self {
        match self {
            Self::Set(variable, expression) if is_known(variable) => {
                Self::Meet(Slot::Variable(variable), expression)
            }
            step => step,
        }
    }
    /// Whether the variable is read or bound here.
    fn has(&self, variable: usize) -> bool {
        let mut found = match self {
            Self::Keep(_) => false,
            Self::Set(own, _) => *own == variable,
            Self::Meet(known, _) => matches!(known, Slot::Variable(own) if *own == variable),
        };
        self.expression()
            .visit(&mut |slot| found |= matches!(slot, Slot::Variable(v) if *v == variable));
        found
    }
}
impl<T> Rule<T> {
    /// Whether matches can get terms that no fact has.
    #[cfg(feature = "engine")]
    pub fn makes_terms(&self) -> bool {
        self.calculations.iter().any(Calculation::makes_terms)
    }
    fn uses(&self, variable: usize) -> bool {
        let negated = self.negations.iter().map(|negation| &negation.atom);
        let made = self.creations.iter().map(|creation| &creation.triple);
        let atoms = self.premises.iter().chain(negated).chain(made);
        let mut slots = atoms.chain([&self.head]).flat_map(|atom| &atom.slots);
        slots.any(|slot| matches!(slot, Slot::Variable(v) if *v == variable))
    }
}
impl Rule<usize> {
    /// Test a condition directly. A translation can give its value to a variable, and then
    /// ask if that is `true`, which is the constant with this position.
    pub(super) fn test_directly(&mut self, truth: usize) {
        let mut place = 0;
        while place + 1 < self.calculations.len() {
            if let Some(condition) = self.condition(place, truth) {
                self.calculations[place] = Calculation::Keep(condition);
                self.calculations.remove(place + 1);
            }
            place += 1;
        }
    }
    fn condition(&self, place: usize, truth: usize) -> Option<Expression<Slot<usize>>> {
        let Calculation::Set(variable, condition) = &self.calculations[place] else {
            return None;
        };
        let is_true = Calculation::Keep(Expression::Compare(
            Comparison::Equal,
            Box::new([
                Expression::Operand(Slot::Variable(*variable)),
                Expression::Operand(Slot::Constant(truth)),
            ]),
        ));
        let mut later = self.calculations[place + 2..].iter();
        let is_only_test = condition.is_condition()
            && self.calculations[place + 1] == is_true
            && !later.any(|later| later.has(*variable))
            && !self.uses(*variable);
        is_only_test.then(|| condition.clone())
    }
}
