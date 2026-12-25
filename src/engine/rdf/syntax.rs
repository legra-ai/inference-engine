//! Reads the N-Triples text of a term.
use crate::expressions::BLANK_NODE_SCOPE;
use iri_rfc3987::Iri;
use rdf_line_codec::{LineSyntax, RdfVersion};
use rdf_structural_model::{Literal, Term, Triple};
use std::io;

/// Reads terms as the dictionary has them. Labels of blank nodes stay as they are.
pub(crate) struct TermSyntax(LineSyntax);
impl TermSyntax {
    /// More levels than any input can have.
    const DEPTH: usize = usize::MAX;

    pub fn new() -> Self {
        let scope = Iri::parse(BLANK_NODE_SCOPE).expect("the scope is an IRI");
        Self(LineSyntax::new(scope.into(), RdfVersion::V12, Self::DEPTH))
    }
    /// The term, which borrows from the text.
    pub fn term<'a>(&'a self, text: &'a mut [u8]) -> io::Result<Term<&'a str>> {
        self.0.parse_term_in_place(text).map_err(io::Error::other)
    }
    pub fn literal<'a>(&'a self, text: &'a mut [u8]) -> io::Result<Literal<&'a str>> {
        match self.term(text)? {
            Term::Literal(literal) => Ok(literal),
            _ => Err(io::Error::other("scratch literal is malformed")),
        }
    }
    /// A term that keeps nothing of the text.
    pub fn owned(&self, text: &str) -> io::Result<Term> {
        self.0.parse_term(text.as_bytes()).map_err(io::Error::other)
    }
    /// A literal that keeps nothing of the text.
    pub fn owned_literal(&self, text: &str) -> io::Result<Literal> {
        match self
            .0
            .parse_term(text.as_bytes())
            .map_err(io::Error::other)?
        {
            Term::Literal(literal) => Ok(literal),
            _ => Err(io::Error::other("scratch literal is malformed")),
        }
    }
    pub fn triple<'a>(&'a self, text: &'a mut [u8]) -> io::Result<Triple<&'a str>> {
        match self.term(text)? {
            Term::Triple(triple) => Ok(*triple),
            _ => Err(io::Error::other("scratch triple term is malformed")),
        }
    }
}
