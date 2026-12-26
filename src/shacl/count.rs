use std::fmt;

/// An `xsd:integer` that a number of things is compared with.
///
/// Numbers outside 64 bits are kept as the nearest one inside, as nothing here can
/// be counted that far. It can be negative, which SHACL allows.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Count(i64);
impl Count {
    #[cfg_attr(not(feature = "engine"), allow(dead_code))]
    pub(crate) const ONE: Self = Self(1);

    /// `None` if the text is no `xsd:integer`.
    #[must_use]
    pub fn parse(lexical: &str) -> Option<Self> {
        let text = lexical.trim_matches([' ', '\t', '\n', '\r']);
        let negative = text.starts_with('-');
        let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let limit = if negative { i64::MIN } else { i64::MAX };
        Some(Self(text.parse().unwrap_or(limit)))
    }
    /// Whether so many are at least this.
    #[must_use]
    pub fn is_reached_by(self, number: u64) -> bool {
        i64::try_from(number).map_or(true, |number| number >= self.0)
    }
    /// Whether so many are more than this.
    #[must_use]
    pub fn is_exceeded_by(self, number: u64) -> bool {
        i64::try_from(number).map_or(true, |number| number > self.0)
    }
}
impl fmt::Display for Count {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
