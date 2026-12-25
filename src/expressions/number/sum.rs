use super::{Number, decimal::Decimal};
use num_bigint::BigInt;

/// A sum of numbers.
///
/// The solutions of a group have no order, and in floating point the order can change the last
/// digits. So everything is added exactly, and only the result is rounded.
#[derive(Debug)]
pub(crate) struct Sum {
    finite: Decimal,
    /// The sum of those that are infinite or no number.
    special: Option<f64>,
    kind: Kind,
}
/// The type of the result: the first one here that can have all of the numbers.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Kind {
    Integer,
    Decimal,
    Float,
    Double,
}
impl Default for Sum {
    fn default() -> Self {
        Self {
            finite: BigInt::ZERO.into(),
            special: None,
            kind: Kind::Integer,
        }
    }
}
impl Sum {
    /// `None` if the sum has too many digits.
    pub fn plus(mut self, number: &Number) -> Option<Self> {
        self.kind = self.kind.max(match number {
            Number::Integer(_) => Kind::Integer,
            Number::Decimal(_) => Kind::Decimal,
            Number::Float(_) => Kind::Float,
            Number::Double(_) => Kind::Double,
        });
        match number {
            Number::Float(_) | Number::Double(_) if !number.to_double().is_finite() => {
                self.special = Some(self.special.unwrap_or(0.0) + number.to_double());
            }
            number => self.finite = self.finite.plus(&number.to_decimal()?)?,
        }
        Some(self)
    }
    /// The sum of what two have. `None` if it has too many digits.
    pub fn with(self, other: Self) -> Option<Self> {
        Some(Self {
            finite: self.finite.plus(&other.finite)?,
            special: match (self.special, other.special) {
                (Some(one), Some(other)) => Some(one + other),
                (one, other) => one.or(other),
            },
            kind: self.kind.max(other.kind),
        })
    }
    pub fn total(self) -> Number {
        let finite = Number::Decimal(self.finite);
        match (self.kind, self.special) {
            (Kind::Double, special) => {
                Number::Double(special.unwrap_or_else(|| finite.to_double()))
            }
            (Kind::Float, Some(special)) => Number::Float(Number::Double(special).to_float()),
            (Kind::Float, None) => Number::Float(finite.to_float()),
            (Kind::Decimal, _) => finite,
            // Integers have an integer as their sum.
            (Kind::Integer, _) => finite.as_integer().unwrap_or(finite),
        }
    }
}
