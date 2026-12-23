//! Facts that contradict each other by the inconsistency rules of OWL 2 RL.
//!
//! The head of such a rule is `false`. It derives no fact, so the rules are applied
//! once, to the finished result of the others ([`checks`]). What each match says is a
//! [`violation`]. Four of the rules are about the members of a list ([`pairs`]).
mod cardinality;
mod checks;
mod members;
mod pairs;
mod violation;
pub use cardinality::Cardinality;
pub(super) use checks::Checks;
pub use pairs::{OwlPairRule, PairRound};
pub(crate) use pairs::{PairLists, PairName, PairNames};
pub(super) use violation::FirstViolation;
pub(crate) use violation::OwlViolations;
pub use violation::{OwlInconsistencyRule, OwlViolation, OwlViolationSink};
