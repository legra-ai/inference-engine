//! The number that a literal is as the maximum of a restriction.
use super::lexicon::Lexicon;
use crate::{
    engine::id::{Id, TermClass},
    reasoning::Cardinality,
};
use rdf_reasoning::{RdfMappedDatatype, RdfSelectedDatatype};
use std::io;

/// A literal whose datatype can have numbers. The rules and the report of unused statements
/// both ask it for the value, so they always agree.
#[derive(Clone, Copy)]
pub(super) struct Maximum(RdfSelectedDatatype);
impl Maximum {
    /// `None` for a term that is no literal with a known value.
    pub fn of(term: Id) -> Option<Self> {
        match term.class() {
            TermClass::Literal(Some(RdfMappedDatatype::Selected(datatype))) => Some(Self(datatype)),
            _ => None,
        }
    }
    /// `text` is the literal in N-Triples syntax.
    pub fn cardinality(self, text: String, lexicon: &Lexicon) -> io::Result<Cardinality> {
        let mut text = text.into_bytes();
        let literal = lexicon.syntax().literal(&mut text)?;
        let policy = lexicon.identity().policy;
        Ok(Cardinality::by_policy(literal.lexical(), self.0, policy))
    }
}
