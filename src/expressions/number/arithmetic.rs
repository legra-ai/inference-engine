use super::{Number, decimal::Decimal};
use num_bigint::BigInt;
use std::cmp::Ordering;

/// What is done with two numbers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Operation {
    Add,
    Subtract,
    Multiply,
    Divide,
}
/// Two numbers of one type: the first of integer, decimal, float and double that both can
/// have.
enum Pair {
    Integers(BigInt, BigInt),
    Decimals(Decimal, Decimal),
    Floats(f32, f32),
    Doubles(f64, f64),
}
impl Pair {
    fn new(a: &Number, b: &Number) -> Option<Self> {
        use Number::{Double, Float, Integer};
        Some(match (a, b) {
            (Integer(a), Integer(b)) => Self::Integers(a.clone(), b.clone()),
            (Double(_), _) | (_, Double(_)) => Self::Doubles(a.to_double(), b.to_double()),
            (Float(_), _) | (_, Float(_)) => Self::Floats(a.to_float(), b.to_float()),
            _ => Self::Decimals(a.to_decimal()?, b.to_decimal()?),
        })
    }
}
impl Operation {
    /// `None` for a division of integers or decimals by zero, and if the result has too many
    /// digits.
    pub fn of(self, a: &Number, b: &Number) -> Option<Number> {
        Some(match Pair::new(a, b)? {
            // The quotient of integers is a decimal.
            Pair::Integers(a, b) if self == Self::Divide => {
                Number::Decimal(self.decimals(&a.into(), &b.into())?)
            }
            Pair::Integers(a, b) => {
                let result = self.decimals(&a.into(), &b.into())?;
                Number::Integer(result.truncated())
            }
            Pair::Decimals(a, b) => Number::Decimal(self.decimals(&a, &b)?),
            Pair::Floats(a, b) => Number::Float(match self {
                Self::Add => a + b,
                Self::Subtract => a - b,
                Self::Multiply => a * b,
                Self::Divide => a / b,
            }),
            Pair::Doubles(a, b) => Number::Double(match self {
                Self::Add => a + b,
                Self::Subtract => a - b,
                Self::Multiply => a * b,
                Self::Divide => a / b,
            }),
        })
    }
    fn decimals(self, a: &Decimal, b: &Decimal) -> Option<Decimal> {
        match self {
            Self::Add => a.plus(b),
            Self::Subtract => a.plus(&b.negated()),
            Self::Multiply => a.times(b),
            Self::Divide => a.divided_by(b),
        }
    }
}
impl Number {
    /// Which is less. `None` if one of them is `NaN`.
    pub fn compare(&self, other: &Self) -> Option<Ordering> {
        match Pair::new(self, other)? {
            Pair::Integers(a, b) => Some(a.cmp(&b)),
            Pair::Decimals(a, b) => Some(a.cmp(&b)),
            Pair::Floats(a, b) => a.partial_cmp(&b),
            Pair::Doubles(a, b) => a.partial_cmp(&b),
        }
    }
    pub fn negated(&self) -> Self {
        match self {
            Self::Integer(value) => Self::Integer(-value),
            Self::Decimal(value) => Self::Decimal(value.negated()),
            Self::Float(value) => Self::Float(-value),
            Self::Double(value) => Self::Double(-value),
        }
    }
    pub fn absolute(&self) -> Self {
        match self {
            Self::Integer(value) => Self::Integer(value.magnitude().clone().into()),
            Self::Decimal(value) if value.is_negative() => self.negated(),
            Self::Decimal(_) => self.clone(),
            Self::Float(value) => Self::Float(value.abs()),
            Self::Double(value) => Self::Double(value.abs()),
        }
    }
    pub fn ceiling(&self) -> Self {
        match self {
            Self::Integer(_) => self.clone(),
            Self::Decimal(value) => Self::Decimal((-value.negated().floor()).into()),
            Self::Float(value) => Self::Float(value.ceil()),
            Self::Double(value) => Self::Double(value.ceil()),
        }
    }
    pub fn floor(&self) -> Self {
        match self {
            Self::Integer(_) => self.clone(),
            Self::Decimal(value) => Self::Decimal(value.floor().into()),
            Self::Float(value) => Self::Float(value.floor()),
            Self::Double(value) => Self::Double(value.floor()),
        }
    }
    /// The nearest integer; of two equally near ones, the greater.
    pub fn rounded(&self) -> Self {
        match self {
            Self::Integer(_) => self.clone(),
            Self::Decimal(value) => Self::Decimal(value.rounded().into()),
            Self::Float(value) => {
                let floor = value.floor();
                let near = if value - floor >= 0.5 {
                    floor + 1.0
                } else {
                    floor
                };
                Self::Float(near.copysign(*value))
            }
            Self::Double(value) => {
                let floor = value.floor();
                let near = if value - floor >= 0.5 {
                    floor + 1.0
                } else {
                    floor
                };
                Self::Double(near.copysign(*value))
            }
        }
    }
}
