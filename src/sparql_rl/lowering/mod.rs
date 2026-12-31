//! From checked rules to Datalog programs of the shared model.
//!
//! A rule becomes one Datalog rule with all its head triples. A `NOT` or `GROUP` that
//! Datalog cannot say in the place where it stands gets rules of its own, with
//! relations that no other rule uses.

mod aggregates;
mod casts;
mod combined;
mod conditions;
mod conjunction;
mod error;
mod expressions;
mod functions;
mod lowered;
mod negation;
mod paths;
mod plain;
mod rule;
mod rule_set;
mod sequence;
mod starts;
mod symbols;
mod walk;

pub use error::{LoweringError, LoweringErrorReason};
pub use lowered::{LoweredLayer, LoweredRuleSet, LoweredRules};
pub(super) use rule_set::Lowering;
#[cfg(feature = "engine")]
pub(super) use symbols::Atoms;
pub use symbols::BASE_TRIPLE_RELATION;
