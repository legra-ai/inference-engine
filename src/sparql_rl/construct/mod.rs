//! Rules that are written as SPARQL `CONSTRUCT` queries, as in SHACL.
//!
//! A query is read into the parts that rules can say, and every other part of SPARQL is refused
//! by its name. The translation keeps what the query means. In SPARQL a `FILTER` is about its
//! whole group, wherever it stands, and a `BIND` without a value leaves its variable unbound. In
//! a rule, both take effect where they stand, and nothing is ever unbound.

#[cfg(feature = "engine")]
mod binding;
#[cfg(all(test, feature = "engine"))]
mod case_tests;
#[cfg(feature = "engine")]
mod cases;
#[cfg(feature = "engine")]
mod compile;
#[cfg(feature = "engine")]
mod condition;
mod error;
#[cfg(feature = "engine")]
mod nodes;
#[cfg(feature = "engine")]
mod order;
#[cfg(all(test, feature = "engine"))]
mod path_tests;
#[cfg(feature = "engine")]
mod paths;
#[cfg(feature = "engine")]
mod query;
#[cfg(feature = "engine")]
mod repeated;
#[cfg(feature = "engine")]
mod steps;
#[cfg(all(test, feature = "engine"))]
mod tests;
#[cfg(feature = "engine")]
mod translate;
#[cfg(feature = "engine")]
mod unbound;

#[cfg(feature = "engine")]
pub(crate) use binding::BoundValue;
#[cfg(feature = "engine")]
pub(crate) use compile::{Origin, RuleFocus};
pub use error::{ConstructError, UnsupportedSparql};
#[cfg(feature = "engine")]
pub(crate) use query::{ConstructQuery, Projection};
#[cfg(feature = "engine")]
pub(in crate::sparql_rl) use query::{Part, PartKind, Pattern, SubSelect};
