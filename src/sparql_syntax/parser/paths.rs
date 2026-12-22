use super::Parser;
use crate::sparql_syntax::token::Punctuation;
use crate::sparql_syntax::{Path, SyntaxError};

impl Parser<'_> {
    pub(super) fn at_path(&self) -> bool {
        self.at_iri()
            || self.at_type()
            || self.at(Punctuation::Caret)
            || self.at(Punctuation::OpenParenthesis)
    }
    /// One predicate, or several with `/`, `^` and parentheses.
    pub(super) fn path(&mut self) -> Result<Path, SyntaxError> {
        let first = self.path_step()?;
        if !self.at(Punctuation::Slash) {
            return Ok(first);
        }
        // bounded: one per step in a text of limited length.
        let mut steps = vec![first];
        while self.accept(Punctuation::Slash)? {
            steps.push(self.path_step()?);
        }
        Ok(Path::Sequence(steps))
    }
    fn path_step(&mut self) -> Result<Path, SyntaxError> {
        if self.accept(Punctuation::Caret)? {
            let path = self.path_part()?;
            return Ok(Path::Inverse(Box::new(path)));
        }
        self.path_part()
    }
    fn path_part(&mut self) -> Result<Path, SyntaxError> {
        if self.at(Punctuation::OpenParenthesis) {
            return self.nested(|parser| {
                parser.take()?;
                let path = parser.path()?;
                parser.expect(Punctuation::CloseParenthesis)?;
                Ok(path)
            });
        }
        if self.accept_type()? {
            return Ok(Path::Predicate(Self::rdf_iri("type")));
        }
        if self.at_iri() {
            return self.iri().map(Path::Predicate);
        }
        Err(self.unexpected("a predicate"))
    }
}
