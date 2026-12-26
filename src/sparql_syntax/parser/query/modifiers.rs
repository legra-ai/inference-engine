use super::super::Parser;
use crate::sparql_syntax::query::{GroupKey, Select, SortKey};
use crate::sparql_syntax::token::{NumberForm, Punctuation, Token};
use crate::sparql_syntax::{Expression, SyntaxError};

impl Parser<'_> {
    /// Everything after the pattern of a query.
    pub(super) fn modifiers(&mut self, select: &mut Select) -> Result<(), SyntaxError> {
        if self.accept_word("GROUP")? {
            self.expect_word("BY")?;
            select.keys = Some(self.some(Self::group_key)?);
        }
        if self.accept_word("HAVING")? {
            select.having = self.some(|parser| parser.value(true, Self::constraint))?;
        }
        if self.accept_word("ORDER")? {
            self.expect_word("BY")?;
            select.order = self.some(Self::sort_key)?;
        }
        // Either one can come first.
        let (mut has_limit, mut has_offset) = (false, false);
        loop {
            if !has_limit && self.accept_word("LIMIT")? {
                select.limit = Some(self.count()?);
                has_limit = true;
            } else if !has_offset && self.accept_word("OFFSET")? {
                select.offset = self.count()?;
                has_offset = true;
            } else {
                break;
            }
        }
        if self.accept_word("VALUES")? {
            select.table = Some(self.table()?);
        }
        Ok(())
    }
    /// One or more parts of a modifier.
    fn some<T>(
        &mut self,
        mut read: impl FnMut(&mut Self) -> Result<T, SyntaxError>,
    ) -> Result<Vec<T>, SyntaxError> {
        let mut all = vec![read(self)?];
        while !self.at_end_of_modifier() {
            all.push(read(self)?);
        }
        Ok(all)
    }
    fn at_end_of_modifier(&self) -> bool {
        let mut words = ["HAVING", "ORDER", "LIMIT", "OFFSET", "VALUES"].into_iter();
        matches!(self.token, Token::End)
            || self.at(Punctuation::CloseBrace)
            || words.any(|word| self.at_word(word))
    }
    fn group_key(&mut self) -> Result<GroupKey, SyntaxError> {
        let position = self.position();
        if self.accept(Punctuation::OpenParenthesis)? {
            let value = self.value(false, Self::expression)?;
            let variable = match self.accept_word("AS")? {
                true => Some(self.variable()?),
                false => match &value.expression {
                    Expression::Variable(variable) if value.computed.is_empty() => {
                        Some(variable.clone())
                    }
                    _ => None,
                },
            };
            self.expect(Punctuation::CloseParenthesis)?;
            return Ok(GroupKey {
                position,
                value,
                variable,
            });
        }
        let named = match self.at_variable() {
            true => Some(self.variable()?),
            false => None,
        };
        let value = self.value(false, |parser| match &named {
            Some(variable) => Ok(Expression::Variable(variable.clone())),
            None => parser.constraint(),
        })?;
        Ok(GroupKey {
            position,
            value,
            variable: named,
        })
    }
    fn sort_key(&mut self) -> Result<SortKey, SyntaxError> {
        let descending = self.accept_word("DESC")?;
        let is_marked = descending || self.accept_word("ASC")?;
        let value = self.value(true, |parser| {
            if is_marked {
                parser.parenthesized().map(|built| built.expression)
            } else if parser.at_variable() {
                parser.variable().map(Expression::Variable)
            } else {
                parser.constraint()
            }
        })?;
        Ok(SortKey { value, descending })
    }
    fn count(&mut self) -> Result<u64, SyntaxError> {
        const EXPECTED: &str = "a whole number below 18446744073709551616";
        let count = match &self.token {
            Token::Number {
                sign: None,
                form: NumberForm::Integer,
                digits,
            } => digits.parse().ok(),
            _ => None,
        };
        let count = count.ok_or_else(|| self.unexpected(EXPECTED))?;
        self.take()?;
        Ok(count)
    }
}
