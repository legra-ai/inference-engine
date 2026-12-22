use crate::sparql_syntax::{Position, SyntaxError, SyntaxErrorReason};

/// The rest of a text, and where it starts.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cursor<'a> {
    rest: &'a str,
    position: Position,
}
impl<'a> Cursor<'a> {
    pub const fn new(text: &'a str) -> Self {
        Self {
            rest: text,
            position: Position::START,
        }
    }
    pub const fn position(&self) -> Position {
        self.position
    }
    pub fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }
    pub fn peek_second(&self) -> Option<char> {
        self.rest.chars().nth(1)
    }
    pub fn starts_with(&self, text: &str) -> bool {
        self.rest.starts_with(text)
    }
    /// Take one character. A line ends with LF, CR or both.
    pub fn next(&mut self) -> Option<char> {
        let mut characters = self.rest.chars();
        let character = characters.next()?;
        self.rest = characters.as_str();
        let ends_line = match character {
            '\n' => true,
            '\r' => !self.rest.starts_with('\n'),
            _ => false,
        };
        self.position = if ends_line {
            self.position.next_line()
        } else {
            self.position.next_column()
        };
        Some(character)
    }
    pub fn skip(&mut self, characters: usize) {
        for _ in 0..characters {
            self.next();
        }
    }
    /// Take characters as long as they fit.
    pub fn take_while(&mut self, fits: impl Fn(char) -> bool) -> &'a str {
        let from = self.rest;
        while self.peek().is_some_and(&fits) {
            self.next();
        }
        self.since(from)
    }
    pub const fn rest(&self) -> &'a str {
        self.rest
    }
    /// What was taken since the rest was `from`.
    pub fn since(&self, from: &'a str) -> &'a str {
        &from[..from.len() - self.rest.len()]
    }
    pub const fn error(&self, reason: SyntaxErrorReason) -> SyntaxError {
        SyntaxError::new(self.position, reason)
    }
}
