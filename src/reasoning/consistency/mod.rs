//! Facts that contradict each other by the inconsistency rules of OWL 2 RL.
//!
//! The head of such a rule is `false`. It derives no fact, so the rules are applied
//! once, to the finished result of the others ([`checks`]). What each match says is a
//! [`violation`].
mod cardinality;
mod checks;
mod violation;
pub use cardinality::Cardinality;
pub(super) use checks::Checks;
pub(super) use violation::FirstViolation;
pub(crate) use violation::OwlViolations;
pub use violation::{OwlViolation, OwlViolationSink};
