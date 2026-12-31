//! Rule programs in the one form that every evaluator of this crate executes.
//!
//! A program arrives as portable Datalog of `datalog-structural-model`, whatever
//! wrote it. Compiling it checks each feature it uses, so an evaluator never meets a
//! rule that it cannot apply. The result is independent of a store; resolving its
//! constants in one gives the rules as terms of that store.
//!
//! A **calculation** of `FILTER` or `SET` is done for each match of all positive premises,
//! in the order of the rule. A premise that stands after it in the rule is read before it,
//! which makes no difference to the matches that are left.
//!
//! A **negated premise** is checked once every variable is bound. Its relation is
//! complete by then, because it belongs to an earlier [stratum](RuleProgram::strata). If the
//! rules of a stratum go on in the later ones, that is not certain, and the run watches it.
//!
//! # Where further features belong
//!
//! - An **aggregate** reads complete relations too, and binds its result as a premise
//!   does. It starts a stratum in the same way.
//! - A **created term** is a variable that gets its value after the
//!   premises matched and before the head is made. The construction of triple terms
//!   already works like this.
//!
//! Until an evaluator has them, compiling a program that uses one is an error that
//! names the feature.
mod atom;
mod calculation;
#[cfg(test)]
mod catalogue_tests;
mod compile;
mod compiler;
mod constant;
mod error;
mod focus;
mod grouping;
// Only the engine makes programs of several steps.
#[cfg_attr(not(feature = "engine"), allow(dead_code))]
mod layered;
mod own;
mod relation;
mod resolved;
mod rule;
mod signature;
mod stages;
mod unfolded;
#[cfg_attr(not(feature = "engine"), allow(dead_code))]
mod union;
#[cfg(test)]
mod union_tests;

pub(crate) use atom::{Atom, Bindings, Slot};
pub(crate) use calculation::Calculation;
#[cfg(all(test, feature = "engine"))]
pub(crate) use compile::COMPILED;
pub use compile::RuleProgram;
pub use constant::RuleConstant;
pub use error::{ProgramError, RulePart};
pub(crate) use focus::Focus;
pub(crate) use grouping::Grouping;
pub(crate) use layered::{Layer, LayeredProgram};
pub(super) use own::OwnRelations;
#[cfg(feature = "engine")]
pub(crate) use own::RelationsOrigin;
pub(crate) use own::{CONFORMING, CONSTRUCTED, SUBCLASSES};
pub use relation::BASE_TRIPLE_RELATION;
#[cfg(feature = "engine")]
pub(crate) use relation::CONCLUDED_TRIPLE_RELATION;
pub(crate) use relation::Relation;
pub(crate) use resolved::ResolvedProgram;
pub use rule::RuleReference;
pub(crate) use rule::{Creation, Negation, Rule};
pub(super) use signature::Signature;
pub(crate) use stages::{Stage, Stages};
