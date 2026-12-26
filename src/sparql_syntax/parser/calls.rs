use super::Parser;
use super::expressions::Built;
use crate::sparql_syntax::token::{Punctuation, Token};
use crate::sparql_syntax::{
    BuiltInCall, BuiltInFunction, Expression, PredicatePattern, SyntaxError, SyntaxErrorReason,
    TermPattern, TriplePattern, TriplesForm,
};

impl Parser<'_> {
    /// What `FILTER` takes: an expression in parentheses, or a call.
    pub fn constraint(&mut self) -> Result<Expression, SyntaxError> {
        let built = if self.at(Punctuation::OpenParenthesis) {
            self.parenthesized()?
        } else if self.at_iri() {
            let name = self.iri()?;
            if !self.at(Punctuation::OpenParenthesis) {
                return Err(self.unexpected("\"(\" and the arguments of the function"));
            }
            self.function(name)?
        } else if matches!(self.token, Token::Word(_)) {
            self.built_in()?
        } else {
            return Err(self.unexpected("a condition in parentheses or a function call"));
        };
        Ok(built.expression)
    }
    pub(super) fn parenthesized(&mut self) -> Result<Built, SyntaxError> {
        self.nested(|parser| {
            parser.expect(Punctuation::OpenParenthesis)?;
            let built = parser.built_expression()?;
            parser.expect(Punctuation::CloseParenthesis)?;
            Ok(built)
        })
    }
    pub(super) fn function(
        &mut self,
        name: iri_rfc3987::Iri<String>,
    ) -> Result<Built, SyntaxError> {
        let (arguments, height) = self.expressions()?;
        self.build(Expression::Function { name, arguments }, height)
    }
    pub(super) fn built_in(&mut self) -> Result<Built, SyntaxError> {
        #[cfg(feature = "engine")]
        if let Some(built) = self.computed()? {
            return Ok(built);
        }
        let position = self.position();
        let function = match &self.token {
            Token::Word(word) => {
                let unknown = || self.error(SyntaxErrorReason::UnknownFunction(word.clone()));
                let function = BuiltInFunction::named(word);
                let function = function.filter(|one| self.reads_queries || !one.is_for_queries());
                function.ok_or_else(unknown)?
            }
            _ => return Err(self.unexpected("a function")),
        };
        self.take()?;
        let (arguments, height) = self.expressions()?;
        if !function.takes(arguments.len()) {
            let found = arguments.len();
            let reason = SyntaxErrorReason::ArgumentCount { function, found };
            return Err(SyntaxError::new(position, reason));
        }
        let base = match function {
            BuiltInFunction::Iri | BuiltInFunction::Uri => self.current_base()?,
            _ => None,
        };
        if function == BuiltInFunction::Bound && !matches!(arguments[0], Expression::Variable(_)) {
            let reason = SyntaxErrorReason::Unexpected {
                expected: "a variable".to_owned(),
                found: "another expression".to_owned(),
            };
            return Err(SyntaxError::new(position, reason));
        }
        let call = BuiltInCall {
            function,
            arguments,
            base,
        };
        self.build(Expression::BuiltIn(call), height)
    }
    /// Expressions in parentheses with commas between them, and the largest height.
    pub(super) fn expressions(&mut self) -> Result<(Vec<Expression>, usize), SyntaxError> {
        self.nested(|parser| {
            parser.expect(Punctuation::OpenParenthesis)?;
            // bounded: the arguments in a text of limited length.
            let mut all = Vec::new();
            let mut height = 0;
            if parser.accept(Punctuation::CloseParenthesis)? {
                return Ok((all, height));
            }
            loop {
                let built = parser.built_expression()?;
                height = height.max(built.height);
                all.push(built.expression);
                if !parser.accept(Punctuation::Comma)? {
                    parser.expect(Punctuation::CloseParenthesis)?;
                    return Ok((all, height));
                }
            }
        })
    }
    /// A triple term of an expression. It has no blank nodes, and another triple term
    /// only as its object.
    pub(super) fn expression_triple(&mut self) -> Result<TriplePattern, SyntaxError> {
        self.nested(|parser| {
            parser.expect(Punctuation::OpenTripleTerm)?;
            #[cfg(feature = "engine")]
            if parser.reading.is_some() && parser.at_literal() {
                return Err(parser.unexpected("a variable or an IRI"));
            }
            let subject = parser.expression_term()?;
            let predicate: PredicatePattern = parser.predicate(TriplesForm::Pattern)?;
            let object = if parser.at(Punctuation::OpenTripleTerm) {
                TermPattern::Triple(Box::new(parser.expression_triple()?))
            } else {
                parser.expression_term()?
            };
            parser.expect(Punctuation::CloseTripleTerm)?;
            Ok(TriplePattern {
                subject,
                predicate,
                object,
            })
        })
    }
    fn expression_term(&mut self) -> Result<TermPattern, SyntaxError> {
        const EXPECTED: &str = "a variable, IRI or literal";
        if self.at_blank_node_label() {
            return Err(self.unexpected(EXPECTED));
        }
        self.plain_term(TriplesForm::Pattern, EXPECTED)
    }
}
