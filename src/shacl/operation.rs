//! What a function of a node expression is in SPARQL.
use crate::sparql_rl::{BinaryOperator, BuiltInCall, BuiltInFunction, Expression, UnaryOperator};
use shacl_structural_model::SparqlFunction;

#[derive(Clone, Copy, Debug)]
pub(super) enum Operation {
    Call(BuiltInFunction),
    Unary(UnaryOperator),
    Binary(BinaryOperator),
    SameValue,
    And,
    Or,
}
impl Operation {
    /// `None` if the engine does not have it.
    pub fn of(function: SparqlFunction) -> Option<Self> {
        type F = SparqlFunction;
        Some(match function {
            F::Plus => Self::Binary(BinaryOperator::Add),
            F::Subtract => Self::Binary(BinaryOperator::Subtract),
            F::Multiply => Self::Binary(BinaryOperator::Multiply),
            F::Divide => Self::Binary(BinaryOperator::Divide),
            F::Equals => Self::Binary(BinaryOperator::Equal),
            F::NotEquals => Self::Binary(BinaryOperator::NotEqual),
            F::LessThan => Self::Binary(BinaryOperator::Less),
            F::LessThanOrEqual => Self::Binary(BinaryOperator::LessOrEqual),
            F::GreaterThan => Self::Binary(BinaryOperator::Greater),
            F::GreaterThanOrEqual => Self::Binary(BinaryOperator::GreaterOrEqual),
            F::UnaryMinus => Self::Unary(UnaryOperator::Minus),
            F::UnaryPlus => Self::Unary(UnaryOperator::Plus),
            F::SameValue => Self::SameValue,
            F::LogicalNot => Self::Unary(UnaryOperator::Not),
            F::LogicalAnd => Self::And,
            F::LogicalOr => Self::Or,
            // The first tells an argument without a value from an error, and rules lack the other.
            F::Bound | F::Rand => return None,
            _ => Self::Call(Self::named(function.local_name())?),
        })
    }
    /// The function of SPARQL that has the same name, but for the case and hyphens.
    fn named(name: &str) -> Option<BuiltInFunction> {
        let letters = |name: &'static str| name.bytes().filter(|byte| *byte != b'_');
        let mut all = BuiltInFunction::ALL.iter().copied();
        all.find(|function| {
            let known = letters(function.keyword()).map(|byte| byte.to_ascii_lowercase());
            let name = name.bytes().filter(|byte| *byte != b'-');
            known.eq(name.map(|byte| byte.to_ascii_lowercase()))
        })
    }
    /// Whether each use gives a term that nothing else has.
    pub const fn makes_terms(self) -> bool {
        type F = BuiltInFunction;
        matches!(self, Self::Call(F::BNode | F::Uuid | F::StrUuid))
    }
    pub fn takes(self, arguments: usize) -> bool {
        match self {
            Self::Unary(_) => arguments == 1,
            Self::Binary(_) | Self::SameValue | Self::And | Self::Or => arguments == 2,
            Self::Call(function) => {
                let most = function.most_arguments();
                arguments >= function.least_arguments() && most.is_none_or(|most| arguments <= most)
            }
        }
    }
    /// The use of it with as many arguments as it takes.
    pub fn call(self, arguments: Vec<Expression>) -> Expression {
        let function = match self {
            Self::Call(function) => function,
            Self::SameValue => return Self::same_value(Self::exactly(arguments)),
            Self::And => return Expression::And(arguments),
            Self::Or => return Expression::Or(arguments),
            Self::Unary(operator) => {
                let [operand] = Self::exactly(arguments);
                return Expression::Unary { operator, operand };
            }
            Self::Binary(operator) => {
                let [left, right] = Self::exactly(arguments);
                return Expression::Binary {
                    operator,
                    left,
                    right,
                };
            }
        };
        Expression::BuiltIn(BuiltInCall {
            function,
            arguments,
            base: None,
        })
    }
    /// How often the calculation has an argument, at most.
    pub const fn uses(self) -> usize {
        match self {
            Self::SameValue => 4,
            _ => 1,
        }
    }
    /// SPARQL 1.2, 17.4.2.2: what `=` says, but that `NaN` has the same value as `NaN`. No other
    /// number differs from itself. `Operation::uses` says how often an argument is there.
    fn same_value(pair: [Box<Expression>; 2]) -> Expression {
        let compare = |operator, [left, right]: [Box<Expression>; 2]| Expression::Binary {
            operator,
            left,
            right,
        };
        let [is_nan, other_is_nan] = pair.clone().map(|value| {
            Expression::And(vec![
                Self::Call(BuiltInFunction::IsNumeric).call(vec![(*value).clone()]),
                compare(BinaryOperator::NotEqual, [value.clone(), value]),
            ])
        });
        Expression::Or(vec![
            compare(BinaryOperator::Equal, pair),
            Expression::And(vec![is_nan, other_is_nan]),
        ])
    }
    fn exactly<const N: usize>(arguments: Vec<Expression>) -> [Box<Expression>; N] {
        let arguments: Vec<_> = arguments.into_iter().map(Box::new).collect();
        arguments
            .try_into()
            .unwrap_or_else(|_| unreachable!("the reader counted the arguments"))
    }
}
