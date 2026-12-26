use super::Parser;
use crate::sparql_syntax::token::Punctuation;
use crate::sparql_syntax::{NegatedSet, Path, Repetition, SyntaxError};
use iri_rfc3987::Iri;

impl Parser<'_> {
    pub(super) fn at_path(&self) -> bool {
        self.at_iri()
            || self.at_type()
            || self.at(Punctuation::Caret)
            || self.at(Punctuation::OpenParenthesis)
            || self.reads_queries && self.at(Punctuation::Not)
    }
    /// One predicate, or a path. Rules only have `/`, `^` and parentheses in it, and queries
    /// all of SPARQL.
    pub(super) fn path(&mut self) -> Result<Path, SyntaxError> {
        let first = self.path_sequence()?;
        if !self.reads_queries || !self.at(Punctuation::Bar) {
            return Ok(first);
        }
        // bounded: one per part in a text of limited length, as the other lists here.
        let mut parts = vec![first];
        while self.accept(Punctuation::Bar)? {
            parts.push(self.path_sequence()?);
        }
        Ok(Path::Alternative(parts))
    }
    fn path_sequence(&mut self) -> Result<Path, SyntaxError> {
        let first = self.path_step()?;
        if !self.at(Punctuation::Slash) {
            return Ok(first);
        }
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
        let path = self.path_primary()?;
        if !self.reads_queries {
            return Ok(path);
        }
        for (sign, repetition) in [
            (Punctuation::Star, Repetition::ZeroOrMore),
            (Punctuation::Plus, Repetition::OneOrMore),
            (Punctuation::Question, Repetition::ZeroOrOne),
        ] {
            if self.accept(sign)? {
                return Ok(Path::Repeated(Box::new(path), repetition));
            }
        }
        Ok(path)
    }
    fn path_primary(&mut self) -> Result<Path, SyntaxError> {
        if self.at(Punctuation::OpenParenthesis) {
            return self.nested(|parser| {
                parser.take()?;
                let path = parser.path()?;
                parser.expect(Punctuation::CloseParenthesis)?;
                Ok(path)
            });
        }
        if self.reads_queries && self.accept(Punctuation::Not)? {
            return self.negated_set().map(Path::Negated);
        }
        self.path_predicate().map(Path::Predicate)
    }
    fn path_predicate(&mut self) -> Result<Iri<String>, SyntaxError> {
        if self.accept_type()? {
            return Ok(Self::rdf_iri("type"));
        }
        if self.at_iri() {
            return self.iri();
        }
        Err(self.unexpected("a predicate"))
    }
    /// What stands after `!`.
    fn negated_set(&mut self) -> Result<NegatedSet, SyntaxError> {
        let mut set = NegatedSet::default();
        if !self.accept(Punctuation::OpenParenthesis)? {
            self.negated_predicate(&mut set)?;
            return Ok(set);
        }
        if self.accept(Punctuation::CloseParenthesis)? {
            set.forwards = Some(Vec::new());
            return Ok(set);
        }
        loop {
            self.negated_predicate(&mut set)?;
            if !self.accept(Punctuation::Bar)? {
                self.expect(Punctuation::CloseParenthesis)?;
                return Ok(set);
            }
        }
    }
    fn negated_predicate(&mut self, set: &mut NegatedSet) -> Result<(), SyntaxError> {
        let side = match self.accept(Punctuation::Caret)? {
            true => &mut set.backwards,
            false => &mut set.forwards,
        };
        side.get_or_insert_default().push(self.path_predicate()?);
        Ok(())
    }
}
