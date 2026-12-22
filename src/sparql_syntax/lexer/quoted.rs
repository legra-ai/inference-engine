use super::cursor::Cursor;
use super::scan::Lexer;
use crate::sparql_syntax::token::Token;
use crate::sparql_syntax::{SyntaxError, SyntaxErrorReason};

impl<'a> Lexer<'a> {
    /// An IRI in angle brackets, or nothing if this is another token.
    pub(super) fn iri(&mut self) -> Result<Option<Token>, SyntaxError> {
        let mut ahead = self.cursor;
        ahead.skip(1);
        let mut iri = String::new();
        loop {
            match ahead.peek() {
                Some('>') => break,
                Some('\\') => match Self::numeric_escape(&mut ahead)? {
                    Some(c) => iri.push(c),
                    None => return Ok(None),
                },
                Some('\0'..=' ' | '<' | '"' | '{' | '}' | '|' | '^' | '`') | None => {
                    return Ok(None);
                }
                Some(c) => {
                    iri.push(c);
                    ahead.next();
                }
            }
        }
        ahead.next();
        self.cursor = ahead;
        Ok(Some(Token::Iri(iri)))
    }
    pub(super) fn string(&mut self, quote: char) -> Result<Token, SyntaxError> {
        let start = self.cursor;
        let long = if quote == '"' { "\"\"\"" } else { "'''" };
        let is_long = self.cursor.starts_with(long);
        let end = if is_long { long } else { &long[..1] };
        self.cursor.skip(end.len());
        let mut value = String::new();
        while !self.cursor.starts_with(end) {
            match self.cursor.peek() {
                None => return Err(start.error(SyntaxErrorReason::UnterminatedString)),
                Some('\r' | '\n') if !is_long => {
                    return Err(start.error(SyntaxErrorReason::LineBreakInString));
                }
                Some('\\') => value.push(self.string_escape()?),
                Some(c) => {
                    value.push(c);
                    self.cursor.next();
                }
            }
        }
        self.cursor.skip(end.len());
        Ok(Token::String {
            value,
            long: is_long,
        })
    }
    fn string_escape(&mut self) -> Result<char, SyntaxError> {
        if let Some(c) = Self::numeric_escape(&mut self.cursor)? {
            return Ok(c);
        }
        let start = self.cursor;
        self.cursor.next();
        let escaped = match self.cursor.next() {
            Some('t') => '\t',
            Some('b') => '\u{8}',
            Some('n') => '\n',
            Some('r') => '\r',
            Some('f') => '\u{C}',
            Some(c @ ('"' | '\'' | '\\')) => c,
            _ => {
                let escape = self.cursor.since(start.rest()).to_owned();
                return Err(start.error(SyntaxErrorReason::InvalidEscape(escape)));
            }
        };
        Ok(escaped)
    }
    /// The character of `\uXXXX` or `\UXXXXXXXX`, if one of these stands here.
    fn numeric_escape(cursor: &mut Cursor<'a>) -> Result<Option<char>, SyntaxError> {
        let start = *cursor;
        let digits = match cursor.peek_second() {
            Some('u') => 4,
            Some('U') => 8,
            _ => return Ok(None),
        };
        cursor.skip(2);
        let from = cursor.rest();
        for _ in 0..digits {
            if !cursor.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                let escape = cursor.since(start.rest()).to_owned();
                return Err(start.error(SyntaxErrorReason::InvalidEscape(escape)));
            }
            cursor.next();
        }
        let code = u32::from_str_radix(cursor.since(from), 16).ok();
        match code.and_then(char::from_u32) {
            Some(c) => Ok(Some(c)),
            None => {
                let escape = cursor.since(start.rest()).to_owned();
                Err(start.error(SyntaxErrorReason::InvalidCharacterCode(escape)))
            }
        }
    }
}
