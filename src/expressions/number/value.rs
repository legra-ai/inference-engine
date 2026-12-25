use super::decimal::Decimal;
use num_bigint::BigInt;
use std::fmt;
use xsd_datatypes::XsdNumericDatatype;

/// The value of a numeric literal, in the type that arithmetic is done in. An integer of a
/// derived type, such as `xsd:byte`, is an integer.
#[derive(Clone, Debug)]
pub(crate) enum Number {
    Integer(BigInt),
    Decimal(Decimal),
    Float(f32),
    Double(f64),
}
impl Number {
    /// The value of a literal. `None` if the datatype is not numeric, the lexical form is not
    /// valid, or the number has too many digits.
    pub fn of(datatype: &str, lexical: &str) -> Option<Self> {
        let datatype = XsdNumericDatatype::try_from_iri(datatype).ok()?;
        datatype.borrow_lexical(lexical).ok()?;
        Some(match datatype {
            XsdNumericDatatype::Decimal => Self::Decimal(Decimal::parse(lexical)?),
            XsdNumericDatatype::Float => Self::Float(Self::floating(lexical)?),
            XsdNumericDatatype::Double => Self::Double(Self::floating(lexical)?),
            _ => Self::Integer(Decimal::parse(lexical)?.truncated()),
        })
    }
    /// Rust reads each form that XML Schema has, and knows `INF` in any case.
    fn floating<F: std::str::FromStr>(lexical: &str) -> Option<F> {
        lexical.parse().ok()
    }
    /// The IRI of its datatype.
    pub const fn datatype(&self) -> &'static str {
        match self {
            Self::Integer(_) => XsdNumericDatatype::Integer.iri(),
            Self::Decimal(_) => XsdNumericDatatype::Decimal.iri(),
            Self::Float(_) => XsdNumericDatatype::Float.iri(),
            Self::Double(_) => XsdNumericDatatype::Double.iri(),
        }
    }
    /// The nearest `xsd:double`.
    pub fn to_double(&self) -> f64 {
        match self {
            Self::Integer(value) => Self::nearest(value),
            Self::Decimal(value) => Self::nearest(value),
            Self::Float(value) => f64::from(*value),
            Self::Double(value) => *value,
        }
    }
    /// The nearest `xsd:float`.
    pub fn to_float(&self) -> f32 {
        match self {
            Self::Integer(value) => Self::nearest(value),
            Self::Decimal(value) => Self::nearest(value),
            Self::Float(value) => *value,
            #[expect(clippy::cast_possible_truncation, reason = "a cast gives the nearest")]
            Self::Double(value) => *value as f32,
        }
    }
    /// The nearest floating point number, which reading the text finds.
    fn nearest<F: std::str::FromStr>(value: &impl fmt::Display) -> F
    where
        F::Err: fmt::Debug,
    {
        let text = value.to_string();
        text.parse().expect("a decimal is a floating point literal")
    }
    /// As a decimal, exactly. `None` for `NaN`, an infinity and a number that is too large.
    pub(super) fn to_decimal(&self) -> Option<Decimal> {
        match self {
            Self::Integer(value) => Some(value.clone().into()),
            Self::Decimal(value) => Some(value.clone()),
            Self::Float(value) => Decimal::of(f64::from(*value)),
            Self::Double(value) => Decimal::of(*value),
        }
    }
    /// The number as `xsd:decimal`, if it is one.
    pub fn as_decimal(&self) -> Option<Self> {
        self.to_decimal().map(Self::Decimal)
    }
    /// The number as `xsd:integer`, without what is after the point.
    pub fn as_integer(&self) -> Option<Self> {
        Some(Self::Integer(self.to_decimal()?.truncated()))
    }
    /// Its effective boolean value.
    pub fn is_true(&self) -> bool {
        match self {
            Self::Integer(value) => *value != BigInt::ZERO,
            Self::Decimal(value) => !value.is_zero(),
            Self::Float(value) => !value.is_nan() && *value != 0.0,
            Self::Double(value) => !value.is_nan() && *value != 0.0,
        }
    }
    fn write_floating(f: &mut fmt::Formatter<'_>, value: f64, shortest: &str) -> fmt::Result {
        if value.is_nan() {
            return f.write_str("NaN");
        }
        if value.is_infinite() {
            return f.write_str(if value > 0.0 { "INF" } else { "-INF" });
        }
        let (mantissa, exponent) = shortest.split_once('E').unwrap_or((shortest, "0"));
        let point = if mantissa.contains('.') { "" } else { ".0" };
        write!(f, "{mantissa}{point}E{exponent}")
    }
}
/// The canonical lexical form.
impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Integer(value) => value.fmt(f),
            Self::Decimal(value) => value.fmt(f),
            Self::Float(value) => Self::write_floating(f, f64::from(*value), &format!("{value:E}")),
            Self::Double(value) => Self::write_floating(f, *value, &format!("{value:E}")),
        }
    }
}
impl From<BigInt> for Number {
    fn from(value: BigInt) -> Self {
        Self::Integer(value)
    }
}
impl From<u64> for Number {
    fn from(value: u64) -> Self {
        Self::Integer(value.into())
    }
}
