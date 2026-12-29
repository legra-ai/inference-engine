//! Functions on texts.
use super::{
    number::Number,
    term_value::{Make, TermValue, Text},
};
use rdf_structural_model::Term;
use std::fmt::Write;

/// Functions of one text and what is looked for in it.
pub(super) struct Search<'a> {
    text: Text<'a>,
    part: &'a str,
}
impl<'a> Search<'a> {
    /// `None` if the arguments do not fit together, such as texts in two languages.
    pub fn new(text: &'a Term, part: &'a Term) -> Option<Self> {
        let (text, part) = (text.text()?, part.text()?);
        text.accepts(&part).then_some(Self {
            text,
            part: part.lexical,
        })
    }
    pub fn contains(&self) -> bool {
        self.text.lexical.contains(self.part)
    }
    pub fn starts(&self) -> bool {
        self.text.lexical.starts_with(self.part)
    }
    pub fn ends(&self) -> bool {
        self.text.lexical.ends_with(self.part)
    }
    /// The text before the first match, or a plain empty text without one.
    pub fn before(&self) -> Option<Term> {
        self.split(|(before, _)| before)
    }
    pub fn after(&self) -> Option<Term> {
        self.split(|(_, after)| after)
    }
    fn split(&self, side: impl Fn((&'a str, &'a str)) -> &'a str) -> Option<Term> {
        match self.text.lexical.split_once(self.part) {
            Some(parts) => self.text.with(side(parts).to_owned()),
            None => Some(Make::text("")),
        }
    }
}

impl Text<'_> {
    pub fn length(&self) -> Number {
        (self.lexical.chars().count() as u64).into()
    }
    /// The characters from a position on, which counts from 1. Both numbers are rounded
    /// before they are added.
    pub fn part(&self, start: &Number, length: Option<&Number>) -> Option<Term> {
        let start = start.rounded().to_double();
        let end = length.map_or(f64::INFINITY, |length| start + length.rounded().to_double());
        let positions = self.lexical.chars().zip(1_u64..);
        #[expect(clippy::cast_precision_loss, reason = "no text has 2^53 characters")]
        let part = positions.filter(|(_, at)| *at as f64 >= start && (*at as f64) < end);
        self.with(part.map(|(character, _)| character).collect())
    }
    /// Every byte that has a meaning in an IRI, or none, as `%` and two digits.
    pub fn encoded(&self) -> Term {
        let mut encoded = String::with_capacity(self.lexical.len());
        for byte in self.lexical.bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                encoded.push(char::from(byte));
            } else {
                write!(encoded, "%{byte:02X}").expect("a string takes all text");
            }
        }
        Make::text(encoded)
    }
}
/// The texts of an argument list after one another.
pub(super) struct Joined;
impl Joined {
    pub fn of(terms: &[impl AsRef<Term>]) -> Option<Term> {
        // bounded: the arguments of one call.
        let texts: Vec<_> = terms
            .iter()
            .map(|t| t.as_ref().text())
            .collect::<Option<_>>()?;
        let Some(first) = texts.first() else {
            return Some(Make::text(""));
        };
        let joined: String = texts.iter().map(|text| text.lexical).collect();
        if texts.iter().all(|text| text.is_like(first)) {
            first.with(joined)
        } else {
            Some(Make::text(joined))
        }
    }
}
/// `LANGMATCHES`: whether a language is in a range such as `en` or `*`.
pub(super) struct LanguageRange<'a>(pub &'a str);
impl LanguageRange<'_> {
    pub fn includes(&self, tag: &str) -> bool {
        // Neither is a language or a range then, and the answer is no.
        if tag.is_empty() || self.0.is_empty() {
            return false;
        }
        if self.0 == "*" {
            return true;
        }
        let Some(start) = tag.get(..self.0.len()) else {
            return false;
        };
        let rest = &tag[self.0.len()..];
        start.eq_ignore_ascii_case(self.0) && (rest.is_empty() || rest.starts_with('-'))
    }
}
