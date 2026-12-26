//! The inference rules of a shapes graph (ADR 0026).
//!
//! Every rule becomes one or more rules of SPARQL RL: one for each target of its shapes. The
//! rules of a layer then run until nothing is new. This version refuses a rule whose result can
//! depend on when it runs in its layer.

mod prefixes;
mod program;
mod reader;
mod rule;
mod selection;
mod template;
#[cfg(test)]
mod tests;

pub(crate) use program::{InferenceRules, Purpose};
