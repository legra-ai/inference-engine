use super::Parser;
use crate::sparql_syntax::token::{Punctuation, Token};
use crate::sparql_syntax::{AggregateArgument, AggregateCall, AggregateFunction, SyntaxError};

impl Parser<'_> {
    /// `COUNT(...)`, `MIN(...)`, `MAX(...)` or `SUM(...)` of a variable.
    pub fn aggregate_call(&mut self) -> Result<AggregateCall, SyntaxError> {
        let function = match &self.token {
            Token::Word(word) => AggregateFunction::named(word),
            _ => None,
        };
        let Some(function) = function else {
            return Err(self.unexpected("COUNT, MIN, MAX or SUM"));
        };
        self.take()?;
        self.expect(Punctuation::OpenParenthesis)?;
        let counts = function == AggregateFunction::Count;
        let distinct = counts && self.accept_word("DISTINCT")?;
        let argument = if counts && self.accept(Punctuation::Star)? {
            AggregateArgument::Solutions
        } else if self.at_variable() {
            AggregateArgument::Variable(self.variable()?)
        } else {
            return Err(self.unexpected(if counts {
                "a variable or \"*\""
            } else {
                "a variable"
            }));
        };
        self.expect(Punctuation::CloseParenthesis)?;
        Ok(AggregateCall {
            function,
            distinct,
            argument,
        })
    }
}
