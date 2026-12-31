//! The inference rules of a shapes graph (ADR 0026).
//!
//! Every rule becomes one or more rules of SPARQL RL: one for each target of its shapes, and for
//! a triple rule also for each way in which its expressions give a triple. The
//! rules of a layer then run together until nothing is new. If the result of one can depend on
//! when it runs, the layer runs in steps, in the order that its author gave the rules.

mod aggregates;
mod branches;
#[cfg(feature = "engine")]
mod calculated;
#[cfg(feature = "engine")]
mod calculation;
mod calls;
mod checks;
mod choice;
mod count;
mod derived;
mod distinct;
mod endless;
mod errors;
mod evaluated;
#[cfg(test)]
mod evaluated_tests;
mod evaluation;
mod functions;
#[cfg(feature = "engine")]
mod grouped;
mod paths;
mod place;
mod program;
mod reader;
mod rule;
mod selection;
mod single;
mod template;
mod temporary;
#[cfg(test)]
mod tests;
mod translation;
mod triple;
mod truth;
mod unmade;

#[cfg(feature = "engine")]
pub(crate) use calculated::{CalculatedValues, Switched};
#[cfg(feature = "engine")]
pub(crate) use calculation::{CalculatedList, CalculatedNodes, FailureQuery};
pub(crate) use checks::{KnownCheck, PartName};
pub(crate) use endless::Endless;
pub(crate) use evaluated::RuleQuery;
pub(crate) use program::{InferenceRules, Purpose};
pub(crate) use unmade::Unmade;
