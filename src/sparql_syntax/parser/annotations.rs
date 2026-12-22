//! Reified triples and annotations.
use super::Parser;
use super::triples::Statements;
use crate::sparql_syntax::token::{Punctuation, Token};
use crate::sparql_syntax::{Position, SyntaxError, TermPattern, TriplePattern, TriplesForm};

impl Parser<'_> {
    pub(super) const fn at_blank_node_label(&self) -> bool {
        matches!(self.token, Token::BlankNodeLabel(_))
    }
    pub(super) fn at_annotation(&self) -> bool {
        self.at(Punctuation::Tilde) || self.at(Punctuation::OpenAnnotation)
    }
    /// `<< subject predicate object ~ reifier >>`. Its value is the reifier.
    pub(super) fn reified_triple(
        &mut self,
        form: TriplesForm,
        statements: &mut Statements,
    ) -> Result<TermPattern, SyntaxError> {
        self.nested(|parser| {
            let position = parser.position();
            parser.expect(Punctuation::OpenReified)?;
            let subject = parser.reified_part(form, statements)?;
            let predicate = parser.predicate(form)?;
            let object = parser.reified_part(form, statements)?;
            let reifier = if parser.at(Punctuation::Tilde) {
                parser.reifier(form)?
            } else {
                TermPattern::BlankNode(parser.fresh_blank_node())
            };
            parser.expect(Punctuation::CloseReified)?;
            let triple = TriplePattern {
                subject,
                predicate,
                object,
            };
            parser.reify(position, &reifier, triple, statements)?;
            Ok(reifier)
        })
    }
    fn reified_part(
        &mut self,
        form: TriplesForm,
        statements: &mut Statements,
    ) -> Result<TermPattern, SyntaxError> {
        if self.at(Punctuation::OpenTripleTerm) {
            return self.triple_term(form);
        }
        if self.at(Punctuation::OpenReified) {
            return self.reified_triple(form, statements);
        }
        if self.accept(Punctuation::OpenBracket)? {
            return self.closed_blank_node();
        }
        self.plain_term(form, "a term of a reified triple")
    }
    fn reify(
        &mut self,
        position: Position,
        reifier: &TermPattern,
        triple: TriplePattern,
        statements: &mut Statements,
    ) -> Result<(), SyntaxError> {
        self.charge(reifier.bytes() + triple.bytes())?;
        let triple = TermPattern::Triple(Box::new(triple));
        Self::state(position, reifier.clone(), "reifies", triple, statements);
        Ok(())
    }
    /// `~` with or without a name behind it.
    fn reifier(&mut self, form: TriplesForm) -> Result<TermPattern, SyntaxError> {
        self.expect(Punctuation::Tilde)?;
        if self.at_variable() || self.at_iri() || self.at_blank_node_label() {
            return self.plain_term(form, "a reifier");
        }
        if self.accept(Punctuation::OpenBracket)? {
            return self.closed_blank_node();
        }
        Ok(TermPattern::BlankNode(self.fresh_blank_node()))
    }
    /// Everything that is said about a triple directly after it.
    pub(super) fn annotations(
        &mut self,
        form: TriplesForm,
        triple: TriplePattern,
        statements: &mut Statements,
    ) -> Result<(), SyntaxError> {
        // An annotation belongs to the reifier directly before it, or to a new one.
        let mut before = None;
        loop {
            let position = self.position();
            if self.at(Punctuation::Tilde) {
                let reifier = self.reifier(form)?;
                self.reify(position, &reifier, triple.clone(), statements)?;
                before = Some(reifier);
            } else if self.at(Punctuation::OpenAnnotation) {
                let reifier = match before.take() {
                    Some(reifier) => reifier,
                    None => {
                        let reifier = TermPattern::BlankNode(self.fresh_blank_node());
                        self.reify(position, &reifier, triple.clone(), statements)?;
                        reifier
                    }
                };
                self.nested(|parser| {
                    parser.take()?;
                    parser.properties(form, &reifier, statements)?;
                    parser.expect(Punctuation::CloseAnnotation)
                })?;
            } else {
                return Ok(());
            }
        }
    }
}
