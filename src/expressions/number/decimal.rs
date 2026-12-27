use num_bigint::{BigInt, Sign};
use std::{cmp::Ordering, fmt};

/// A finite decimal number: a coefficient, and how many of its digits are after the point.
///
/// The last digit after the point is never zero, so equal numbers have equal fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Decimal {
    coefficient: BigInt,
    scale: u32,
}
impl Decimal {
    /// Digits that a number can have on either side of the point. With more it is too large
    /// for arithmetic, which XPath makes an error.
    pub const MOST_DIGITS: u32 = 4096;
    /// Digits after the point that a quotient has at most. XPath asks for 18 digits in all.
    const QUOTIENT_DIGITS: u32 = 18;

    /// `None` if it has too many digits.
    pub fn new(coefficient: BigInt, scale: u32) -> Option<Self> {
        // Each decimal digit takes more than three bits.
        if coefficient.bits() > u64::from(Self::MOST_DIGITS) * 4 {
            return None;
        }
        let mut number = Self { coefficient, scale };
        number.strip();
        let digits = number.coefficient.magnitude().to_string().len();
        let whole = digits.saturating_sub(number.scale as usize);
        let most = Self::MOST_DIGITS as usize;
        (whole <= most && number.scale as usize <= most).then_some(number)
    }
    fn strip(&mut self) {
        while self.scale > 0 {
            let (quotient, rest) = (&self.coefficient / 10, &self.coefficient % 10);
            if rest != BigInt::ZERO {
                return;
            }
            self.coefficient = quotient;
            self.scale -= 1;
        }
    }
    /// An integer, and how many of its last digits stand behind the point.
    pub const fn parts(&self) -> (&BigInt, u32) {
        (&self.coefficient, self.scale)
    }
    /// From the lexical form of an `xsd:decimal`, which was checked before.
    pub fn parse(lexical: &str) -> Option<Self> {
        let (whole, fraction) = lexical.split_once('.').unwrap_or((lexical, ""));
        let fraction = fraction.trim_end_matches('0');
        let most = Self::MOST_DIGITS as usize;
        let significant = whole.trim_start_matches(['+', '-']).trim_start_matches('0');
        if significant.len() > most || fraction.len() > most {
            return None;
        }
        let is_negative = whole.starts_with('-');
        let digits = format!("{significant}{fraction}");
        let coefficient = match digits.as_str() {
            "" => BigInt::ZERO,
            digits => digits.parse::<BigInt>().ok()?,
        };
        let coefficient = if is_negative {
            -coefficient
        } else {
            coefficient
        };
        Self::new(coefficient, u32::try_from(fraction.len()).ok()?)
    }
    /// The exact value of a finite double. `None` for the others.
    pub fn of(value: f64) -> Option<Self> {
        let bits = value.to_bits();
        let raised = i64::try_from((bits >> 52) & 0x7ff).ok()?;
        let fraction = bits & ((1 << 52) - 1);
        let (significand, exponent) = match raised {
            0x7ff => return None,
            0 => (fraction, -1074),
            raised => (fraction | (1 << 52), raised - 1075),
        };
        let significand = match value.is_sign_negative() {
            true => -BigInt::from(significand),
            false => BigInt::from(significand),
        };
        let power = u32::try_from(exponent.unsigned_abs()).ok()?;
        if exponent >= 0 {
            return Self::new(significand << power, 0);
        }
        // Each halving is a multiplication by five, and one digit more after the point.
        Self::new(significand * BigInt::from(5).pow(power), power)
    }
    fn raised(&self, scale: u32) -> BigInt {
        &self.coefficient * BigInt::from(10).pow(scale - self.scale)
    }
    fn aligned(&self, other: &Self) -> (BigInt, BigInt, u32) {
        let scale = self.scale.max(other.scale);
        (self.raised(scale), other.raised(scale), scale)
    }
    pub fn plus(&self, other: &Self) -> Option<Self> {
        let (a, b, scale) = self.aligned(other);
        Self::new(a + b, scale)
    }
    pub fn times(&self, other: &Self) -> Option<Self> {
        let product = &self.coefficient * &other.coefficient;
        Self::new(product, self.scale + other.scale)
    }
    /// The quotient, rounded to the nearest number with [`Self::QUOTIENT_DIGITS`]; of two
    /// equally near ones, the one further from zero. `None` for a division by zero.
    pub fn divided_by(&self, other: &Self) -> Option<Self> {
        if other.is_zero() {
            return None;
        }
        let (a, b, _) = self.aligned(other);
        let is_negative = (a.sign() == Sign::Minus) != (b.sign() == Sign::Minus);
        let dividend = a.magnitude() * BigInt::from(10).pow(Self::QUOTIENT_DIGITS).magnitude();
        let quotient = (dividend * 2_u32 + b.magnitude()) / (b.magnitude() * 2_u32);
        let sign = if is_negative { Sign::Minus } else { Sign::Plus };
        Self::new(BigInt::from_biguint(sign, quotient), Self::QUOTIENT_DIGITS)
    }
    pub fn negated(&self) -> Self {
        Self {
            coefficient: -&self.coefficient,
            scale: self.scale,
        }
    }
    pub fn is_zero(&self) -> bool {
        self.coefficient == BigInt::ZERO
    }
    pub fn is_negative(&self) -> bool {
        self.coefficient.sign() == Sign::Minus
    }
    /// The largest integer that is not greater.
    pub fn floor(&self) -> BigInt {
        let unit = BigInt::from(10).pow(self.scale);
        // The division rounds toward zero.
        let quotient = &self.coefficient / &unit;
        if self.is_negative() && self.scale > 0 {
            quotient - 1
        } else {
            quotient
        }
    }
    /// Without the digits after the point.
    pub fn truncated(&self) -> BigInt {
        &self.coefficient / BigInt::from(10).pow(self.scale)
    }
    /// The nearest integer; of two equally near ones, the greater.
    pub fn rounded(&self) -> BigInt {
        let half = Self {
            coefficient: BigInt::from(5),
            scale: 1,
        };
        let (a, b, scale) = self.aligned(&half);
        let coefficient = a + b;
        let mut sum = Self { coefficient, scale };
        sum.strip();
        sum.floor()
    }
}
impl From<BigInt> for Decimal {
    fn from(coefficient: BigInt) -> Self {
        Self {
            coefficient,
            scale: 0,
        }
    }
}
impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Decimal {
    fn cmp(&self, other: &Self) -> Ordering {
        let (a, b, _) = self.aligned(other);
        a.cmp(&b)
    }
}
/// The canonical form of XML Schema 1.1, which has no point in an integer.
impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_negative() {
            f.write_str("-")?;
        }
        let digits = self.coefficient.magnitude().to_string();
        let scale = self.scale as usize;
        if scale == 0 {
            return f.write_str(&digits);
        }
        let digits = format!("{digits:0>width$}", width = scale + 1);
        let (whole, fraction) = digits.split_at(digits.len() - scale);
        write!(f, "{whole}.{fraction}")
    }
}
