//! The syntax that SPARQL 1.2 and languages built on it have in common.
//!
//! Tokens, RDF terms and triple terms, triple patterns, the paths `/` and `^`,
//! prefixes, expressions and aggregate calls, with the parser that reads them.
//! Nothing here depends on a language that uses it, so this module can become a
//! crate. Only what [`crate::sparql_rl`] exports of it is public.
//!
//! Limits on size and nesting apply to every text, so input that nobody checked
//! ends in a [`SyntaxError`] and not in a stack overflow.

mod aggregate;
mod builtin;
mod characters;
mod error;
mod expression;
mod lexer;
mod limits;
mod literal_text;
mod parser;
mod path;
mod position;
mod prologue;
mod reason;
mod term;
mod token;
mod triples;

pub use aggregate::{AggregateArgument, AggregateCall, AggregateFunction};
pub use builtin::BuiltInFunction;
pub use error::SyntaxError;
pub use expression::{BinaryOperator, BuiltInCall, Expression, UnaryOperator};
pub use limits::SyntaxLimits;
pub use path::{Path, PathPattern};
pub use position::Position;
pub use prologue::ParseOptions;
pub use reason::SyntaxErrorReason;
pub use term::{BlankNode, BlankNodeLabel, PredicatePattern, TermPattern, TriplePattern, Variable};
pub use triples::{TriplesItem, TriplesStatement};

pub(crate) use literal_text::LiteralText;
pub(crate) use parser::Parser;
pub(crate) use token::Punctuation;
pub(crate) use triples::TriplesForm;
