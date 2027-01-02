//! What functions read from terms, and the terms that they make.
use super::number::Number;
use iri_rfc3987::Iri;
use rdf_structural_model::{Literal, LiteralFacets, LiteralMetadata, Term};
use xsd_datatypes::{XsdBooleanValue, XsdNumericDatatype};

pub(super) const XSD_BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";
pub(super) const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

/// A term as a value.
pub(super) trait TermValue {
    fn literal_value(&self) -> Option<&Literal>;
    /// Whether this is a valid number, of any length.
    fn is_numeric(&self) -> bool {
        self.literal_value().is_some_and(|literal| {
            let datatype = literal.metadata().datatype().as_str();
            XsdNumericDatatype::try_from_iri(datatype)
                .is_ok_and(|datatype| datatype.check_lexical(literal.lexical()).is_ok())
        })
    }
    /// The number to calculate with, if it is a valid one that is not too long for that.
    fn number(&self) -> Option<Number> {
        let literal = self.literal_value()?;
        Number::of(literal.metadata().datatype().as_str(), literal.lexical())
    }
    fn boolean(&self) -> Option<bool> {
        let literal = self.literal_value()?;
        if literal.metadata().datatype().as_str() != XSD_BOOLEAN {
            return None;
        }
        let value = XsdBooleanValue::parse_lexical(literal.lexical()).ok()?;
        Some(value.value())
    }
    /// The text of an `xsd:string`.
    fn plain_text(&self) -> Option<&str> {
        let literal = self.literal_value()?;
        let is_plain = literal.metadata().datatype().as_str() == XSD_STRING;
        is_plain.then(|| literal.lexical())
    }
    /// A string, with or without a language and a direction.
    fn text(&self) -> Option<Text<'_>> {
        let literal = self.literal_value()?;
        let metadata = literal.metadata();
        let is_text = !matches!(metadata.facets(), LiteralFacets::None)
            || metadata.datatype().as_str() == XSD_STRING;
        is_text.then(|| Text {
            lexical: literal.lexical(),
            metadata,
        })
    }
    /// The effective boolean value.
    fn truth(&self) -> Option<bool> {
        if let Some(text) = self.plain_text() {
            return Some(!text.is_empty());
        }
        self.boolean().or_else(|| Some(self.number()?.is_true()))
    }
}
impl TermValue for Term {
    fn literal_value(&self) -> Option<&Literal> {
        match self {
            Self::Literal(literal) => Some(literal),
            _ => None,
        }
    }
}

/// A string literal.
#[derive(Clone, Copy)]
pub(super) struct Text<'a> {
    pub lexical: &'a str,
    metadata: &'a LiteralMetadata,
}
impl Text<'_> {
    fn is_plain(&self) -> bool {
        matches!(self.metadata.facets(), LiteralFacets::None)
    }
    /// Another text with the same language and direction.
    pub fn with(&self, lexical: String) -> Option<Term> {
        let literal = Literal::try_new(lexical, self.metadata.clone());
        literal.ok().map(Term::Literal)
    }
    /// Whether both have the same language and direction, or both none.
    pub fn is_like(&self, other: &Self) -> bool {
        self.metadata.facets() == other.metadata.facets()
    }
    /// Whether the other text can be looked for in this one.
    pub fn accepts(&self, other: &Self) -> bool {
        other.is_plain() || self.is_like(other)
    }
}

/// Makes terms.
pub(super) struct Make;
impl Make {
    pub fn text(text: impl Into<String>) -> Term {
        Term::Literal(Literal::string(text))
    }
    pub fn truth(value: bool) -> Option<Term> {
        Self::typed(value.to_string(), XSD_BOOLEAN)
    }
    pub fn number(number: &Number) -> Option<Term> {
        Self::typed(number.to_string(), number.datatype())
    }
    pub fn typed(lexical: String, datatype: &str) -> Option<Term> {
        let datatype = Iri::parse(datatype).ok()?.to_owned();
        Literal::typed(lexical, datatype).ok().map(Term::Literal)
    }
}
