//! The syntax that SPARQL 1.2 and languages built on it have in common.
//!
//! Tokens, RDF terms and triple terms, triple patterns, property paths, prefixes,
//! expressions and aggregate calls, with the parser that reads them. In the texts of
//! rules, a path only has `/` and `^`.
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
#[cfg(feature = "engine")]
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        unused_imports,
        reason = "SPARQL constraints and rules of SHACL read their queries with it"
    )
)]
pub(crate) mod query;
mod reason;
mod term;
mod token;
mod triples;

/// The graph with the statements of the input alone, in the queries of rules.
#[cfg(feature = "engine")]
pub(crate) const BASE_GRAPH: &str = "urn:graph:base";

pub use aggregate::{AggregateArgument, AggregateCall, AggregateFunction};
pub use builtin::BuiltInFunction;
pub use error::SyntaxError;
pub use expression::{BinaryOperator, BuiltInCall, Expression, UnaryOperator};
pub use limits::SyntaxLimits;
pub use path::{NegatedSet, Path, PathPattern, Repetition};
pub use position::Position;
pub use prologue::ParseOptions;
pub use reason::SyntaxErrorReason;
pub use term::{BlankNode, BlankNodeLabel, PredicatePattern, TermPattern, TriplePattern, Variable};
pub use triples::{TriplesItem, TriplesStatement};

pub(crate) use literal_text::LiteralText;
pub(crate) use parser::Parser;
pub(crate) use token::Punctuation;
pub(crate) use triples::TriplesForm;
