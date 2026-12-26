use super::cursor::Cursor;
use crate::sparql_syntax::characters::NameCharacter;
use crate::sparql_syntax::token::{NumberForm, Punctuation, Sign, Token};
use crate::sparql_syntax::{Position, SyntaxError, SyntaxErrorReason};

/// Splits a text into tokens.
#[derive(Debug)]
pub(in crate::sparql_syntax) struct Lexer<'a> {
    pub(super) cursor: Cursor<'a>,
    /// Whether `?` and `|` alone are tokens. Only the paths of queries have them.
    pub(in crate::sparql_syntax) reads_queries: bool,
}
impl<'a> Lexer<'a> {
    pub const fn new(text: &'a str) -> Self {
        Self {
            cursor: Cursor::new(text),
            reads_queries: false,
        }
    }
    /// The next token and where it starts. At the end of the text this stays
    /// [`Token::End`].
    pub fn token(&mut self) -> Result<(Position, Token), SyntaxError> {
        self.skip_space();
        let position = self.cursor.position();
        let Some(first) = self.cursor.peek() else {
            return Ok((position, Token::End));
        };
        let second = self.cursor.peek_second();
        let digit_follows = second.is_some_and(|c| c.is_ascii_digit());
        let token = match first {
            '<' => match self.iri()? {
                Some(iri) => iri,
                None => self.punctuation(first)?,
            },
            '"' | '\'' => self.string(first)?,
            '@' => self.language()?,
            '?' if self.reads_queries && !second.is_some_and(char::starts_variable) => {
                self.punctuation(first)?
            }
            '?' | '$' => self.variable(first)?,
            '_' if second == Some(':') => self.blank_node_label()?,
            ':' if second == Some('=') => self.punctuation(first)?,
            '0'..='9' => self.number(None),
            '.' if digit_follows => self.number(None),
            '+' if self.number_after_sign() => self.number(Some(Sign::Plus)),
            '-' if self.number_after_sign() => self.number(Some(Sign::Minus)),
            _ => match self.name(first)? {
                Some(name) => name,
                None => self.punctuation(first)?,
            },
        };
        Ok((position, token))
    }
    fn skip_space(&mut self) {
        loop {
            self.cursor
                .take_while(|c| matches!(c, ' ' | '\t' | '\r' | '\n'));
            if self.cursor.peek() != Some('#') {
                return;
            }
            self.cursor.take_while(|c| !matches!(c, '\r' | '\n'));
        }
    }
    fn punctuation(&mut self, first: char) -> Result<Token, SyntaxError> {
        let mut all = Punctuation::ALL.iter();
        let found = all.find(|token| self.cursor.starts_with(token.as_str()));
        let is_known = |found: &&Punctuation| {
            self.reads_queries || !matches!(found, Punctuation::Bar | Punctuation::Question)
        };
        let Some(&found) = found.filter(is_known) else {
            let reason = SyntaxErrorReason::UnexpectedCharacter(first);
            return Err(self.cursor.error(reason));
        };
        self.cursor.skip(found.as_str().len());
        Ok(Token::Punctuation(found))
    }
    fn number_after_sign(&self) -> bool {
        let mut following = self.cursor.rest().chars().skip(1);
        match following.next() {
            Some('.') => following.next().is_some_and(|c| c.is_ascii_digit()),
            next => next.is_some_and(|c| c.is_ascii_digit()),
        }
    }
    fn number(&mut self, sign: Option<Sign>) -> Token {
        if sign.is_some() {
            self.cursor.skip(1);
        }
        let from = self.cursor.rest();
        let mut form = NumberForm::Integer;
        self.digits();
        if self.cursor.peek() == Some('.') {
            let mut ahead = self.cursor;
            ahead.skip(1);
            let fraction = !ahead.take_while(|c| c.is_ascii_digit()).is_empty();
            // Without a digit after it, a dot belongs to the number only before an
            // exponent; otherwise it ends the triple.
            if fraction || Self::exponent(ahead).is_some() {
                self.cursor = ahead;
                form = NumberForm::Decimal;
            }
        }
        if let Some(after) = Self::exponent(self.cursor) {
            self.cursor = after;
            form = NumberForm::Double;
        }
        Token::Number {
            sign,
            form,
            digits: self.cursor.since(from).to_owned(),
        }
    }
    fn digits(&mut self) {
        self.cursor.take_while(|c| c.is_ascii_digit());
    }
    /// Where the text continues after an exponent, if one starts here.
    fn exponent(mut cursor: Cursor<'a>) -> Option<Cursor<'a>> {
        if !matches!(cursor.peek(), Some('e' | 'E')) {
            return None;
        }
        cursor.skip(1);
        if matches!(cursor.peek(), Some('+' | '-')) {
            cursor.skip(1);
        }
        let digits = cursor.take_while(|c| c.is_ascii_digit());
        (!digits.is_empty()).then_some(cursor)
    }
}
