//! Terms of the statements that the command makes itself.
use super::{TermText, vocab::xsd};
use iri_rfc3987::Iri;
use rdf_structural_model as model;
use std::{borrow::Cow, fmt, io};

/// An absolute IRI. It is displayed in N-Triples syntax.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(in crate::cli) struct NamedNode(Cow<'static, str>);
impl NamedNode {
    /// An IRI of a vocabulary.
    pub const fn known(iri: &'static str) -> Self {
        Self(Cow::Borrowed(iri))
    }
    /// # Errors
    /// The text is no absolute IRI.
    pub fn new(iri: impl Into<String>) -> io::Result<Self> {
        let iri = Iri::parse_owned(iri.into()).map_err(|(error, iri)| {
            io::Error::other(format!("{iri:?} is no absolute IRI: {error}"))
        })?;
        Ok(Self(Cow::Owned(iri.into_string())))
    }
    /// An IRI that the command made, and that is absolute by the way it did so.
    pub fn trusted(iri: String) -> Self {
        Self(Cow::Owned(iri))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl fmt::Display for NamedNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{}>", self.0)
    }
}

/// A literal without a language.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::cli) struct Literal(model::Literal);
impl Literal {
    pub fn string(value: impl Into<String>) -> Self {
        Self(model::Literal::string(value))
    }
    /// # Panics
    /// The datatype is one of those for a text with a language.
    pub fn typed(value: impl Into<String>, datatype: &NamedNode) -> Self {
        let datatype = Iri::parse_owned(datatype.as_str().to_owned());
        let datatype = datatype.expect("a named node is an absolute IRI");
        let literal = model::Literal::typed(value, datatype);
        Self(literal.expect("the datatype needs no language"))
    }
    pub fn value(&self) -> &str {
        self.0.lexical()
    }
    #[cfg(test)]
    pub fn tagged(value: &str, language: &str) -> Self {
        let language = model::LanguageTag::try_new(language.to_owned()).unwrap();
        Self(model::Literal::language_tagged(value, language))
    }
}
impl From<bool> for Literal {
    fn from(value: bool) -> Self {
        Self::typed(value.to_string(), &xsd::BOOLEAN)
    }
}
impl fmt::Display for Literal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = TermText::of_literal(&self.0.as_ref(), usize::MAX);
        f.write_str(&text.map_err(|_| fmt::Error)?.into_string())
    }
}

/// The object of a statement.
#[derive(Clone, Debug)]
pub(in crate::cli) enum Term {
    NamedNode(NamedNode),
    Literal(Literal),
}
impl From<NamedNode> for Term {
    fn from(node: NamedNode) -> Self {
        Self::NamedNode(node)
    }
}
impl From<Literal> for Term {
    fn from(literal: Literal) -> Self {
        Self::Literal(literal)
    }
}
impl fmt::Display for Term {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NamedNode(node) => node.fmt(f),
            Self::Literal(literal) => literal.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terms_are_displayed_in_n_triples_syntax() {
        let iri = NamedNode::new("https://e.org/é").unwrap();
        assert_eq!(iri.to_string(), "<https://e.org/é>");
        assert!(NamedNode::new("relative").is_err());
        assert!(NamedNode::new("urn:a b").is_err());
        let text = Term::from(Literal::string("a \"b\"\n"));
        assert_eq!(text.to_string(), r#""a \"b\"\n""#);
        let yes = Literal::from(true);
        assert_eq!(
            yes.to_string(),
            "\"true\"^^<http://www.w3.org/2001/XMLSchema#boolean>"
        );
    }
}
