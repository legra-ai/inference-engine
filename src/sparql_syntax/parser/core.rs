use crate::sparql_syntax::lexer::Lexer;
use crate::sparql_syntax::prologue::Prologue;
use crate::sparql_syntax::token::{Punctuation, Token};
use crate::sparql_syntax::{BlankNode, ParseOptions, Position, SyntaxError, SyntaxErrorReason};
#[cfg(feature = "engine")]
use iri_rfc3987::Iri;
use std::mem;

/// Reads the parts of a text one after the other.
#[derive(Debug)]
pub(crate) struct Parser<'a> {
    lexer: Lexer<'a>,
    pub(super) token: Token,
    position: Position,
    pub(super) prologue: Prologue,
    levels: usize,
    most_levels: usize,
    anonymous: usize,
    /// Whether the text is a SPARQL query, which has some more functions and paths than rules.
    pub(super) reads_queries: bool,
    /// Set inside an expression of a whole query.
    #[cfg(feature = "engine")]
    pub(super) reading: Option<super::query::Reading>,
    #[cfg(feature = "engine")]
    pub(in crate::sparql_syntax) path: crate::sparql_syntax::query::PathVariable,
    /// How many parts of expressions a variable stands for.
    #[cfg(feature = "engine")]
    pub(super) stand_ins: usize,
}
impl<'a> Parser<'a> {
    pub fn new(text: &'a str, options: &ParseOptions) -> Result<Self, SyntaxError> {
        let limits = &options.limits;
        let at_start = |reason| SyntaxError::new(Position::START, reason);
        if text.len() > limits.text_bytes() {
            return Err(at_start(SyntaxErrorReason::TextTooLong {
                bytes: text.len(),
                limit: limits.text_bytes(),
            }));
        }
        let mut lexer = Lexer::new(text);
        let (position, token) = lexer.token()?;
        Ok(Self {
            lexer,
            token,
            position,
            prologue: Prologue::new(options).map_err(at_start)?,
            levels: 0,
            most_levels: limits.nesting(),
            anonymous: 0,
            reads_queries: false,
            #[cfg(feature = "engine")]
            reading: None,
            #[cfg(feature = "engine")]
            path: crate::sparql_syntax::query::PathVariable::Ordinary,
            #[cfg(feature = "engine")]
            stand_ins: 0,
        })
    }
    /// Read a SPARQL query with these prefixes, which its text can replace.
    #[cfg(feature = "engine")]
    pub fn for_queries<'p>(
        mut self,
        prefixes: impl IntoIterator<Item = (&'p str, &'p Iri<String>)>,
    ) -> Self {
        // The first token of a query is a word, and is the same one either way.
        self.reads_queries = true;
        self.lexer.reads_queries = true;
        for (prefix, namespace) in prefixes {
            self.prologue.declare(prefix.to_owned(), namespace.clone());
        }
        self
    }
    /// Where the next token starts.
    pub const fn position(&self) -> Position {
        self.position
    }
    pub fn at_end(&self) -> bool {
        self.token == Token::End
    }
    pub fn at(&self, punctuation: Punctuation) -> bool {
        self.token == Token::Punctuation(punctuation)
    }
    pub fn at_word(&self, keyword: &str) -> bool {
        matches!(&self.token, Token::Word(word) if word.eq_ignore_ascii_case(keyword))
    }
    pub const fn at_iri(&self) -> bool {
        matches!(self.token, Token::Iri(_) | Token::PrefixedName { .. })
    }
    pub const fn at_variable(&self) -> bool {
        matches!(self.token, Token::Variable(_))
    }
    #[cfg(feature = "engine")]
    pub(super) fn at_path_variable(&self) -> bool {
        matches!(&self.token, Token::Variable(name) if name == "PATH")
    }
    /// Take the next token.
    pub(super) fn take(&mut self) -> Result<Token, SyntaxError> {
        let (position, token) = self.lexer.token()?;
        self.position = position;
        Ok(mem::replace(&mut self.token, token))
    }
    pub fn accept(&mut self, punctuation: Punctuation) -> Result<bool, SyntaxError> {
        let found = self.at(punctuation);
        if found {
            self.take()?;
        }
        Ok(found)
    }
    pub fn accept_word(&mut self, keyword: &str) -> Result<bool, SyntaxError> {
        let found = self.at_word(keyword);
        if found {
            self.take()?;
        }
        Ok(found)
    }
    pub fn expect(&mut self, punctuation: Punctuation) -> Result<(), SyntaxError> {
        if self.accept(punctuation)? {
            Ok(())
        } else {
            Err(self.unexpected(&format!("{:?}", punctuation.as_str())))
        }
    }
    pub fn expect_word(&mut self, keyword: &str) -> Result<(), SyntaxError> {
        if self.accept_word(keyword)? {
            Ok(())
        } else {
            Err(self.unexpected(keyword))
        }
    }
    /// The error that something else should stand here.
    pub fn unexpected(&self, expected: &str) -> SyntaxError {
        self.error(SyntaxErrorReason::Unexpected {
            expected: expected.to_owned(),
            found: self.token.to_string(),
        })
    }
    pub(super) const fn error(&self, reason: SyntaxErrorReason) -> SyntaxError {
        SyntaxError::new(self.position, reason)
    }
    /// Read a part that can contain itself.
    pub(super) fn nested<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<T, SyntaxError>,
    ) -> Result<T, SyntaxError> {
        self.check_levels(self.levels + 1, self.most_levels)?;
        self.levels += 1;
        let result = read(self);
        self.levels -= 1;
        result
    }
    /// Refuse a tree that is too high. It needs less of the stack than the nesting does
    /// while the parser reads it, so it can be higher.
    pub(super) const fn check_height(&self, height: usize) -> Result<(), SyntaxError> {
        self.check_levels(height, 2 * self.most_levels)
    }
    const fn check_levels(&self, levels: usize, limit: usize) -> Result<(), SyntaxError> {
        if levels > limit {
            return Err(self.error(SyntaxErrorReason::NestedTooDeep { limit }));
        }
        Ok(())
    }
    /// Count bytes that the tree has because a term is repeated.
    pub(super) fn charge(&mut self, bytes: usize) -> Result<(), SyntaxError> {
        let charged = self.prologue.charge(bytes);
        charged.map_err(|reason| self.error(reason))
    }
    /// A blank node that the text does not name.
    pub fn fresh_blank_node(&mut self) -> BlankNode {
        self.anonymous += 1;
        BlankNode::Anonymous(self.anonymous)
    }
}
