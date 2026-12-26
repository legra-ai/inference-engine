//! Rules that are written as SPARQL `CONSTRUCT` queries, as in SHACL.
//!
//! A query is read into the parts that rules can say, and every other part of SPARQL is refused
//! by its name. The translation keeps what the query means. In SPARQL a `FILTER` is about its
//! whole group, wherever it stands, and a `BIND` without a value leaves its variable unbound. In
//! a rule, both take effect where they stand, and nothing is ever unbound.

mod binding;
mod compile;
mod condition;
mod error;
mod query;
#[cfg(test)]
mod tests;
mod translate;
mod unbound;

pub(crate) use binding::BoundValue;
pub(crate) use compile::{Origin, RuleFocus};
pub use error::{ConstructError, UnsupportedSparql};
pub(crate) use query::{ConstructQuery, Projection};
pub(in crate::sparql_rl) use query::{Part, PartKind, Pattern, SubSelect};
