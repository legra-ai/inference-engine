//! The inference rules of a shapes graph (ADR 0026).
//!
//! Every rule becomes one or more rules of SPARQL RL: one for each target of its shapes, and for
//! a triple rule also for each way in which its expressions give a triple. The
//! rules of a layer then run together until nothing is new. If the result of one can depend on
//! when it runs, the layer runs in steps, in the order that its author gave the rules.

mod evaluation;
mod place;
mod prefixes;
mod program;
mod reader;
mod rule;
mod selection;
mod template;
#[cfg(test)]
mod tests;
mod triple;

pub(crate) use program::{InferenceRules, Purpose};
