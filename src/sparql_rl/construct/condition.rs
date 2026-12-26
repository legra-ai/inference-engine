//! Expressions with variables that can be without a value, which rules do not have.
use crate::sparql_syntax::{BuiltInCall, BuiltInFunction, Expression, UnaryOperator, Variable};
use iri_rfc3987::Iri;
use rdf_structural_model::Literal;
use std::collections::HashSet;

/// Variables without a value.
// bounded: variables that one query names.
pub(super) type Unbound<'a> = HashSet<&'a Variable>;

impl Expression {
    /// Whether it certainly has no value if these variables have none.
    pub(super) fn fails_without(&self, unbound: &Unbound<'_>) -> bool {
        let any = |parts: &[Self]| parts.iter().any(|part| part.fails_without(unbound));
        let all = |parts: &[Self]| parts.iter().all(|part| part.fails_without(unbound));
        match self {
            Self::Variable(variable) => unbound.contains(variable),
            Self::Iri(_) | Self::Literal(_) => false,
            Self::Triple(triple) => {
                let mut fails = false;
                triple.visit_variables(&mut |variable| fails |= unbound.contains(variable));
                fails
            }
            // One side can be enough without the other.
            Self::And(parts) | Self::Or(parts) => all(parts),
            Self::Unary { operand, .. } => operand.fails_without(unbound),
            Self::Binary { left, right, .. } => {
                left.fails_without(unbound) || right.fails_without(unbound)
            }
            Self::In {
                value, candidates, ..
            } => !candidates.is_empty() && value.fails_without(unbound),
            Self::BuiltIn(call) => match call.function {
                BuiltInFunction::Bound => false,
                BuiltInFunction::Coalesce => all(&call.arguments),
                BuiltInFunction::If => any(&call.arguments[..1]) || all(&call.arguments[1..]),
                _ => any(&call.arguments),
            },
            Self::Function { arguments, .. } => any(arguments),
        }
    }
    /// Whether it certainly is not true, or has no value, if these variables have none.
    pub(super) fn is_untrue_without(&self, unbound: &Unbound<'_>) -> bool {
        match self {
            Self::And(parts) => parts.iter().any(|part| part.is_untrue_without(unbound)),
            Self::Or(parts) => parts.iter().all(|part| part.is_untrue_without(unbound)),
            Self::BuiltIn(call) if call.function == BuiltInFunction::Bound => {
                matches!(&call.arguments[..], [Self::Variable(one)] if unbound.contains(one))
            }
            other => other.fails_without(unbound),
        }
    }
    /// The same for the solutions of a rule, in which only the variables that `has_value`
    /// accepts have a value, and those always.
    pub(super) fn settled(self, has_value: &impl Fn(&Variable) -> bool) -> Self {
        let settled = self.with_parts(&mut |part| part.settled(has_value));
        let Self::BuiltIn(mut call) = settled else {
            return settled;
        };
        match call.function {
            BuiltInFunction::Bound => match &call.arguments[..] {
                [Self::Variable(variable)] => Self::truth(has_value(variable)),
                _ => Self::BuiltIn(call),
            },
            BuiltInFunction::Coalesce => {
                let mut missing = Vec::new();
                for choice in &call.arguments {
                    choice.visit_variables(&mut |variable| {
                        if !has_value(variable) {
                            missing.push(variable.clone());
                        }
                    });
                }
                let missing: Unbound<'_> = missing.iter().collect();
                let can_have_value = |choice: &Self| !choice.fails_without(&missing);
                if call.arguments.iter().any(can_have_value) {
                    call.arguments.retain(can_have_value);
                }
                match <[Self; 1]>::try_from(call.arguments) {
                    Ok([only]) => only,
                    Err(arguments) => Self::BuiltIn(BuiltInCall { arguments, ..call }),
                }
            }
            BuiltInFunction::If => {
                let chosen = match &call.arguments[0] {
                    condition if *condition == Self::truth(true) => 1,
                    condition if *condition == Self::truth(false) => 2,
                    _ => return Self::BuiltIn(call),
                };
                call.arguments.swap_remove(chosen)
            }
            _ => Self::BuiltIn(call),
        }
    }
    pub(super) fn truth(value: bool) -> Self {
        let datatype = Iri::<String>::known("http://www.w3.org/2001/XMLSchema#boolean");
        let literal = Literal::typed(value.to_string(), datatype);
        Self::Literal(literal.expect("a truth value has no language"))
    }
    /// Whether it is this constant, also behind `!`.
    pub(super) fn is_always_true(&self) -> bool {
        match self {
            Self::Unary {
                operator: UnaryOperator::Not,
                operand,
            } => **operand == Self::truth(false),
            other => *other == Self::truth(true),
        }
    }
    /// The same expression with other direct parts.
    pub(super) fn with_parts(self, change: &mut impl FnMut(Self) -> Self) -> Self {
        let all = |parts: Vec<Self>, change: &mut dyn FnMut(Self) -> Self| {
            parts.into_iter().map(change).collect()
        };
        match self {
            Self::Variable(_) | Self::Iri(_) | Self::Literal(_) | Self::Triple(_) => self,
            Self::Or(parts) => Self::Or(all(parts, change)),
            Self::And(parts) => Self::And(all(parts, change)),
            Self::Unary { operator, operand } => Self::Unary {
                operator,
                operand: Box::new(change(*operand)),
            },
            Self::Binary {
                operator,
                left,
                right,
            } => Self::Binary {
                operator,
                left: Box::new(change(*left)),
                right: Box::new(change(*right)),
            },
            Self::In {
                value,
                negated,
                candidates,
            } => Self::In {
                value: Box::new(change(*value)),
                negated,
                candidates: all(candidates, change),
            },
            Self::BuiltIn(call) => Self::BuiltIn(BuiltInCall {
                arguments: all(call.arguments, change),
                ..call
            }),
            Self::Function { name, arguments } => Self::Function {
                name,
                arguments: all(arguments, change),
            },
        }
    }
}
