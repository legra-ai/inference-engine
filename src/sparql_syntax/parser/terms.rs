use super::Parser;
use crate::sparql_syntax::token::{Punctuation, Token};
use crate::sparql_syntax::{
    BlankNode, BlankNodeLabel, PredicatePattern, SyntaxError, SyntaxErrorReason, TermPattern,
    TriplePattern, TriplesForm,
};

impl Parser<'_> {
    /// Refuse a variable where the grammar has none.
    pub(super) fn check_variable(&self, form: TriplesForm) -> Result<(), SyntaxError> {
        match &self.token {
            Token::Variable(_) if form == TriplesForm::Data => {
                let variable = self.token.to_string();
                Err(self.error(SyntaxErrorReason::VariableInData(variable)))
            }
            _ => Ok(()),
        }
    }
    /// A term without shorthand: a variable, IRI, literal or labelled blank node.
    pub(super) fn plain_term(
        &mut self,
        form: TriplesForm,
        expected: &str,
    ) -> Result<TermPattern, SyntaxError> {
        self.check_variable(form)?;
        if self.at_variable() {
            return self.variable().map(TermPattern::Variable);
        }
        if self.at_iri() {
            return self.iri().map(TermPattern::Iri);
        }
        if self.at_literal() {
            return self.literal().map(TermPattern::Literal);
        }
        let Token::BlankNodeLabel(label) = &mut self.token else {
            return Err(self.unexpected(expected));
        };
        let label = BlankNodeLabel::new(std::mem::take(label));
        self.take()?;
        Ok(TermPattern::BlankNode(BlankNode::Labelled(label)))
    }
    /// One predicate, not a path.
    pub(super) fn predicate(&mut self, form: TriplesForm) -> Result<PredicatePattern, SyntaxError> {
        self.check_variable(form)?;
        if self.at_variable() {
            return self.variable().map(PredicatePattern::Variable);
        }
        if self.accept_type()? {
            return Ok(PredicatePattern::Iri(Self::rdf_iri("type")));
        }
        if self.at_iri() {
            return self.iri().map(PredicatePattern::Iri);
        }
        Err(self.unexpected("a predicate"))
    }
    pub(super) fn at_type(&self) -> bool {
        matches!(&self.token, Token::Word(word) if word == "a")
    }
    /// The keyword `a`, the only one whose case matters.
    pub(super) fn accept_type(&mut self) -> Result<bool, SyntaxError> {
        let found = self.at_type();
        if found {
            self.take()?;
        }
        Ok(found)
    }
    /// A blank node written as `[ ]`, after its opening bracket.
    pub(super) fn closed_blank_node(&mut self) -> Result<TermPattern, SyntaxError> {
        self.expect(Punctuation::CloseBracket)?;
        Ok(TermPattern::BlankNode(self.fresh_blank_node()))
    }
    /// `<<( subject predicate object )>>`, from its opening on.
    pub(super) fn triple_term(&mut self, form: TriplesForm) -> Result<TermPattern, SyntaxError> {
        self.nested(|parser| {
            parser.expect(Punctuation::OpenTripleTerm)?;
            let subject = parser.triple_term_part(form)?;
            let predicate = parser.predicate(form)?;
            let object = parser.triple_term_part(form)?;
            parser.expect(Punctuation::CloseTripleTerm)?;
            Ok(TermPattern::Triple(Box::new(TriplePattern {
                subject,
                predicate,
                object,
            })))
        })
    }
    fn triple_term_part(&mut self, form: TriplesForm) -> Result<TermPattern, SyntaxError> {
        if self.at(Punctuation::OpenTripleTerm) {
            return self.triple_term(form);
        }
        if self.accept(Punctuation::OpenBracket)? {
            return self.closed_blank_node();
        }
        self.plain_term(form, "a term of a triple term")
    }
}
