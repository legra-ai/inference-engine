use super::Parser;
use crate::sparql_syntax::token::Punctuation;
use crate::sparql_syntax::{
    Path, PathPattern, Position, PredicatePattern, SyntaxError, SyntaxErrorReason, TermPattern,
    TriplePattern, TriplesForm, TriplesItem, TriplesStatement,
};
#[cfg(feature = "engine")]
use crate::sparql_syntax::{Variable, query::PathVariable};

// bounded: the triples of a text of limited length.
pub(super) type Statements = Vec<TriplesStatement>;

/// What stands between subject and object.
enum Verb {
    Predicate(PredicatePattern),
    Path(Path),
}
impl From<Path> for Verb {
    fn from(path: Path) -> Self {
        match path {
            Path::Predicate(iri) => Self::Predicate(PredicatePattern::Iri(iri)),
            path => Self::Path(path),
        }
    }
}

impl Parser<'_> {
    /// Whether triples can start here.
    pub fn at_triples(&self) -> bool {
        use Punctuation::{OpenBracket, OpenParenthesis, OpenReified, OpenTripleTerm};
        let opens = [OpenBracket, OpenParenthesis, OpenReified, OpenTripleTerm];
        self.at_iri()
            || self.at_variable()
            || self.at_literal()
            || self.at_blank_node_label()
            || opens.into_iter().any(|opening| self.at(opening))
    }
    /// Triples with dots between them, and possibly one at the end.
    pub fn triples(
        &mut self,
        form: TriplesForm,
        statements: &mut Statements,
    ) -> Result<(), SyntaxError> {
        loop {
            self.triples_same_subject(form, statements)?;
            if !self.accept(Punctuation::Dot)? || !self.at_triples() {
                return Ok(());
            }
        }
    }
    fn triples_same_subject(
        &mut self,
        form: TriplesForm,
        statements: &mut Statements,
    ) -> Result<(), SyntaxError> {
        let (subject, complete) = self.node(form, statements)?;
        if complete && !self.at_verb() {
            return Ok(());
        }
        self.properties(form, &subject, statements)
    }
    fn at_verb(&self) -> bool {
        self.at_variable() || self.at_path()
    }
    /// A term or one of the shorthand forms, and whether it can be a statement alone.
    fn node(
        &mut self,
        form: TriplesForm,
        statements: &mut Statements,
    ) -> Result<(TermPattern, bool), SyntaxError> {
        if self.at(Punctuation::OpenTripleTerm) {
            return Ok((self.triple_term(form)?, false));
        }
        if self.at(Punctuation::OpenReified) {
            return Ok((self.reified_triple(form, statements)?, true));
        }
        if self.at(Punctuation::OpenBracket) {
            return self.nested(|parser| parser.bracketed(form, statements));
        }
        if self.at(Punctuation::OpenParenthesis) {
            return self.nested(|parser| parser.collection(form, statements));
        }
        Ok((self.plain_term(form, "a term")?, false))
    }
    /// `[ ]` or `[ predicate object ... ]`.
    fn bracketed(
        &mut self,
        form: TriplesForm,
        statements: &mut Statements,
    ) -> Result<(TermPattern, bool), SyntaxError> {
        self.take()?;
        if self.at(Punctuation::CloseBracket) {
            return Ok((self.closed_blank_node()?, false));
        }
        let node = TermPattern::BlankNode(self.fresh_blank_node());
        self.properties(form, &node, statements)?;
        self.expect(Punctuation::CloseBracket)?;
        Ok((node, true))
    }
    /// `( )` or `( term ... )`.
    fn collection(
        &mut self,
        form: TriplesForm,
        statements: &mut Statements,
    ) -> Result<(TermPattern, bool), SyntaxError> {
        self.take()?;
        let nil = TermPattern::Iri(Self::rdf_iri("nil"));
        if self.accept(Punctuation::CloseParenthesis)? {
            return Ok((nil, false));
        }
        let first = TermPattern::BlankNode(self.fresh_blank_node());
        let mut cell = first.clone();
        loop {
            let position = self.position();
            let (element, _) = self.node(form, statements)?;
            Self::state(position, cell.clone(), "first", element, statements);
            if self.at(Punctuation::CloseParenthesis) {
                Self::state(position, cell, "rest", nil, statements);
                self.take()?;
                return Ok((first, true));
            }
            let next = TermPattern::BlankNode(self.fresh_blank_node());
            Self::state(position, cell, "rest", next.clone(), statements);
            cell = next;
        }
    }
    /// Add a triple whose predicate is from the RDF vocabulary.
    pub(super) fn state(
        position: Position,
        subject: TermPattern,
        predicate: &str,
        object: TermPattern,
        statements: &mut Statements,
    ) {
        statements.push(TriplesStatement {
            position,
            item: TriplesItem::Triple(TriplePattern {
                subject,
                predicate: PredicatePattern::Iri(Self::rdf_iri(predicate)),
                object,
            }),
        });
    }
    /// Predicates with their objects, at least one.
    pub(super) fn properties(
        &mut self,
        form: TriplesForm,
        subject: &TermPattern,
        statements: &mut Statements,
    ) -> Result<(), SyntaxError> {
        loop {
            let position = self.position();
            let verb = self.verb(form)?;
            loop {
                self.object(form, position, subject, &verb, statements)?;
                if !self.accept(Punctuation::Comma)? {
                    break;
                }
            }
            if !self.accept(Punctuation::Semicolon)? {
                return Ok(());
            }
            while self.accept(Punctuation::Semicolon)? {}
            if !self.at_verb() {
                return Ok(());
            }
        }
    }
    fn verb(&mut self, form: TriplesForm) -> Result<Verb, SyntaxError> {
        if let Some(verb) = self.substitute(form)? {
            return Ok(verb);
        }
        if form != TriplesForm::Pattern || !self.at_path() {
            return self.predicate(form).map(Verb::Predicate);
        }
        self.path().map(Verb::from)
    }
    /// What the variable `PATH` stands for as a predicate, if it is a special one.
    #[cfg(feature = "engine")]
    fn substitute(&mut self, form: TriplesForm) -> Result<Option<Verb>, SyntaxError> {
        if !self.at_path_variable() {
            return Ok(None);
        }
        let verb = match self.path.clone() {
            PathVariable::Ordinary => return Ok(None),
            PathVariable::Predicate => {
                Verb::Predicate(PredicatePattern::Variable(Variable::new("PATH".to_owned())))
            }
            PathVariable::Path(path) => path.into(),
        };
        if form != TriplesForm::Pattern && matches!(verb, Verb::Path(_)) {
            return Err(self.unexpected("one predicate"));
        }
        self.take()?;
        Ok(Some(verb))
    }
    #[cfg(not(feature = "engine"))]
    const fn substitute(&self, _: TriplesForm) -> Result<Option<Verb>, SyntaxError> {
        Ok(None)
    }
    fn object(
        &mut self,
        form: TriplesForm,
        position: Position,
        subject: &TermPattern,
        verb: &Verb,
        statements: &mut Statements,
    ) -> Result<(), SyntaxError> {
        let (object, _) = self.node(form, statements)?;
        let subject = subject.clone();
        match verb {
            Verb::Predicate(predicate) => {
                let predicate = predicate.clone();
                let triple = TriplePattern {
                    subject,
                    predicate,
                    object,
                };
                self.charge(triple.bytes())?;
                let item = TriplesItem::Triple(triple.clone());
                statements.push(TriplesStatement { position, item });
                self.annotations(form, triple, statements)
            }
            Verb::Path(path) => {
                if self.at_annotation() {
                    return Err(self.error(SyntaxErrorReason::AnnotatedPath));
                }
                self.charge(subject.bytes() + path.bytes())?;
                let item = TriplesItem::Path(PathPattern {
                    subject,
                    path: path.clone(),
                    object,
                });
                statements.push(TriplesStatement { position, item });
                Ok(())
            }
        }
    }
}
