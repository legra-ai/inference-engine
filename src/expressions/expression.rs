use super::{Function, NewTerm, Places, number::Operation};
use std::cmp::Ordering;

/// How two values are compared.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Comparison {
    Equal,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}
impl Comparison {
    /// The answer for values that have an order. `Equal` also has one for others.
    pub const fn accepts(self, order: Ordering) -> bool {
        match self {
            Self::Equal => order.is_eq(),
            Self::Less => order.is_lt(),
            Self::LessOrEqual => order.is_le(),
            Self::Greater => order.is_gt(),
            Self::GreaterOrEqual => order.is_ge(),
        }
    }
}

/// An expression over operands of some kind: the variables and constants of a rule.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Expression<T> {
    Operand(T),
    Truth(bool),
    Not(Box<Self>),
    And(Box<[Self; 2]>),
    Or(Box<[Self; 2]>),
    /// The condition, and the values if it is true and if it is false.
    If(Box<[Self; 3]>),
    Compare(Comparison, Box<[Self; 2]>),
    /// Whether the first value equals one of the others.
    In(Box<Self>, Vec<Self>),
    Calculate(Operation, Box<[Self; 2]>),
    /// The first one that has a value.
    // bounded: the arguments of one call, as below.
    Coalesce(Vec<Self>),
    Call(Function, Vec<Self>),
}
impl<T> Expression<T> {
    /// The same expression over other operands.
    pub fn map<U>(&self, operand: &mut impl FnMut(&T) -> U) -> Expression<U> {
        let mut two = |pair: &[Self; 2]| Box::new([pair[0].map(operand), pair[1].map(operand)]);
        match self {
            Self::And(pair) => Expression::And(two(pair)),
            Self::Or(pair) => Expression::Or(two(pair)),
            Self::Compare(comparison, pair) => Expression::Compare(*comparison, two(pair)),
            Self::Calculate(operation, pair) => Expression::Calculate(*operation, two(pair)),
            Self::Operand(value) => Expression::Operand(operand(value)),
            Self::Truth(value) => Expression::Truth(*value),
            Self::Not(inner) => Expression::Not(Box::new(inner.map(operand))),
            Self::If(parts) => Expression::If(Box::new(parts.each_ref().map(|p| p.map(operand)))),
            Self::In(value, candidates) => Expression::In(
                Box::new(value.map(operand)),
                candidates.iter().map(|c| c.map(operand)).collect(),
            ),
            Self::Coalesce(choices) => {
                Expression::Coalesce(choices.iter().map(|c| c.map(operand)).collect())
            }
            Self::Call(function, arguments) => Expression::Call(
                *function,
                arguments.iter().map(|a| a.map(operand)).collect(),
            ),
        }
    }
    /// A term that a rule makes. [`Self::own_new_terms`] says what it belongs to.
    pub const fn new_term(kind: NewTerm) -> Self {
        let (rule, place) = (0, 0);
        Self::Call(Function::New { kind, rule, place }, Vec::new())
    }
    /// The blank node that belongs to a text, and to what new terms belong to.
    pub fn new_blank_node_for(text: Self) -> Self {
        let (kind, rule, place) = (NewTerm::BlankNodeFor, 0, 0);
        Self::Call(Function::New { kind, rule, place }, vec![text])
    }
    /// Say to which solutions of which rule new terms belong.
    pub fn own_new_terms(&mut self, rule: usize, places: &mut Places, solution: &[T])
    where
        T: Clone,
    {
        if let Self::Call(
            Function::New {
                rule: owner,
                place: own,
                kind,
            },
            arguments,
        ) = self
        {
            // Only a text is there, which can have new terms itself.
            for text in arguments.iter_mut() {
                text.own_new_terms(rule, places, solution);
            }
            *owner = rule;
            // The same text gives the same node everywhere in one solution.
            *own = match kind {
                NewTerm::BlankNodeFor => places.solution(),
                _ => places.place(),
            };
            let solution = solution.iter().cloned().map(Self::Operand);
            arguments.splice(0..0, solution);
            return;
        }
        let parts: &mut [Self] = match self {
            Self::Operand(_) | Self::Truth(_) => &mut [],
            Self::Not(inner) => std::slice::from_mut(inner),
            Self::And(pair)
            | Self::Or(pair)
            | Self::Compare(_, pair)
            | Self::Calculate(_, pair) => pair.as_mut_slice(),
            Self::If(parts) => parts.as_mut_slice(),
            Self::In(value, candidates) => {
                value.own_new_terms(rule, places, solution);
                candidates
            }
            Self::Call(_, parts) | Self::Coalesce(parts) => parts,
        };
        for part in parts {
            part.own_new_terms(rule, places, solution);
        }
    }
    /// Whether the value is always true or false.
    pub fn is_condition(&self) -> bool {
        match self {
            Self::Truth(_)
            | Self::Not(_)
            | Self::And(_)
            | Self::Or(_)
            | Self::Compare(..)
            | Self::In(..) => true,
            Self::Call(function, _) => function.is_condition(),
            Self::Operand(_) | Self::If(_) | Self::Coalesce(_) | Self::Calculate(..) => false,
        }
    }
    /// Whether the value can be a triple term that nothing else has.
    pub fn makes_triple_terms(&self) -> bool {
        let mut makes = false;
        self.visit_parts(&mut |part| makes |= matches!(part, Self::Call(Function::Triple, _)));
        makes && !self.is_condition()
    }
    /// The datatypes that the value can have, unless a term that it is calculated from
    /// has or names it.
    pub fn datatypes(&self) -> impl Iterator<Item = &'static str> {
        // bounded: one for each part of one expression.
        let mut found = Vec::new();
        self.visit_parts(&mut |part| match part {
            Self::Calculate(..) => found.extend(["integer", "decimal"]),
            Self::Call(function, _) => found.extend(function.datatype()),
            part if part.is_condition() => found.push("boolean"),
            _ => {}
        });
        found.into_iter()
    }
    /// Whether some literal gets a datatype that is no constant.
    pub fn has_open_datatype(&self, is_constant: &impl Fn(&T) -> bool) -> bool {
        let mut is_open = false;
        self.visit_parts(&mut |part| {
            if let Self::Call(Function::StrDt, arguments) = part {
                is_open |= !matches!(&arguments[1], Self::Operand(o) if is_constant(o));
            }
        });
        is_open
    }
    /// Look at each operand.
    pub fn visit<'a>(&'a self, look: &mut impl FnMut(&'a T)) {
        self.visit_parts(&mut |part| {
            if let Self::Operand(value) = part {
                look(value);
            }
        });
    }
    /// Look at this and at each expression in it.
    pub(super) fn visit_parts<'a>(&'a self, look: &mut impl FnMut(&'a Self)) {
        look(self);
        let parts: &[Self] = match self {
            Self::Operand(_) | Self::Truth(_) => &[],
            Self::Not(inner) => std::slice::from_ref(inner),
            Self::And(pair)
            | Self::Or(pair)
            | Self::Compare(_, pair)
            | Self::Calculate(_, pair) => pair.as_slice(),
            Self::If(parts) => parts.as_slice(),
            Self::In(value, candidates) => {
                value.visit_parts(look);
                candidates
            }
            Self::Call(_, parts) | Self::Coalesce(parts) => parts,
        };
        for part in parts {
            part.visit_parts(look);
        }
    }
}
