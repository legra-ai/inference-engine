use super::cursor::Cursor;
use super::scan::Lexer;
use crate::sparql_syntax::characters::NameCharacter;
use crate::sparql_syntax::token::Token;
use crate::sparql_syntax::{SyntaxError, SyntaxErrorReason};

impl<'a> Lexer<'a> {
    pub(super) fn variable(&mut self, mark: char) -> Result<Token, SyntaxError> {
        let start = self.cursor;
        self.cursor.skip(1);
        if !self.cursor.peek().is_some_and(char::starts_variable) {
            return Err(start.error(SyntaxErrorReason::UnexpectedCharacter(mark)));
        }
        let name = self.cursor.take_while(char::continues_variable);
        Ok(Token::Variable(name.to_owned()))
    }
    pub(super) fn blank_node_label(&mut self) -> Result<Token, SyntaxError> {
        let start = self.cursor;
        self.cursor.skip(2);
        if !self.cursor.peek().is_some_and(char::starts_variable) {
            return Err(start.error(SyntaxErrorReason::UnexpectedCharacter('_')));
        }
        Ok(Token::BlankNodeLabel(self.dotted_name().to_owned()))
    }
    pub(super) fn language(&mut self) -> Result<Token, SyntaxError> {
        let start = self.cursor;
        self.cursor.skip(1);
        let from = self.cursor.rest();
        if self
            .cursor
            .take_while(|c| c.is_ascii_alphabetic())
            .is_empty()
        {
            return Err(start.error(SyntaxErrorReason::UnexpectedCharacter('@')));
        }
        while let Some(after) = Self::subtag(self.cursor, 1, |c| c.is_ascii_alphanumeric()) {
            self.cursor = after;
        }
        if let Some(after) = Self::subtag(self.cursor, 2, |c| c.is_ascii_alphabetic()) {
            self.cursor = after;
        }
        Ok(Token::Language(self.cursor.since(from).to_owned()))
    }
    /// Where the text continues after some hyphens with letters behind them.
    fn subtag(
        mut cursor: Cursor<'a>,
        hyphens: usize,
        fits: impl Fn(char) -> bool,
    ) -> Option<Cursor<'a>> {
        if !cursor.starts_with(&"--"[..hyphens]) {
            return None;
        }
        cursor.skip(hyphens);
        (!cursor.take_while(fits).is_empty()).then_some(cursor)
    }
    /// A prefixed name or a word, if one starts here.
    pub(super) fn name(&mut self, first: char) -> Result<Option<Token>, SyntaxError> {
        let start = self.cursor;
        let prefix = if first.starts_prefix() {
            self.dotted_name()
        } else {
            ""
        };
        if self.cursor.peek() == Some(':') {
            self.cursor.skip(1);
            return Ok(Some(Token::PrefixedName {
                prefix: prefix.to_owned(),
                local: self.local_name()?,
            }));
        }
        self.cursor = start;
        let word = self
            .cursor
            .take_while(|c| c == '_' || c.is_ascii_alphanumeric());
        Ok((!word.is_empty()).then(|| Token::Word(word.to_owned())))
    }
    /// Characters of a name with dots between them, but none at the end.
    fn dotted_name(&mut self) -> &'a str {
        let from = self.cursor.rest();
        loop {
            self.cursor.take_while(char::continues_name);
            let mut ahead = self.cursor;
            if ahead.take_while(|c| c == '.').is_empty()
                || !ahead.peek().is_some_and(char::continues_name)
            {
                return self.cursor.since(from);
            }
            self.cursor = ahead;
        }
    }
    /// What follows the colon of a prefixed name, escapes decoded.
    fn local_name(&mut self) -> Result<String, SyntaxError> {
        let mut local = String::new();
        let mut started = false;
        loop {
            let mut ahead = self.cursor;
            let dots = if started {
                ahead.take_while(|c| c == '.')
            } else {
                ""
            };
            let from = ahead.rest();
            let part = match ahead.peek() {
                Some('\\') => Self::local_escape(&mut ahead)?,
                Some('%') => {
                    let escape = ahead;
                    ahead.skip(1);
                    let digits = ahead.rest().bytes().take(2);
                    if digits.filter(u8::is_ascii_hexdigit).count() != 2 {
                        let reason = SyntaxErrorReason::InvalidEscape("%".to_owned());
                        return Err(escape.error(reason));
                    }
                    ahead.skip(2);
                    ahead.since(from)
                }
                Some(c) if c == ':' || c.starts_variable() || started && c.continues_name() => {
                    ahead.take_while(|c| c == ':' || c.continues_name())
                }
                _ => return Ok(local),
            };
            local.push_str(dots);
            local.push_str(part);
            self.cursor = ahead;
            started = true;
        }
    }
    fn local_escape(cursor: &mut Cursor<'a>) -> Result<&'a str, SyntaxError> {
        const ESCAPED: &str = "_~.-!$&'()*+,;=/?#@%";
        let start = *cursor;
        cursor.skip(1);
        let from = cursor.rest();
        match cursor.next() {
            Some(c) if ESCAPED.contains(c) => Ok(cursor.since(from)),
            _ => {
                let escape = cursor.since(start.rest()).to_owned();
                Err(start.error(SyntaxErrorReason::InvalidEscape(escape)))
            }
        }
    }
}
