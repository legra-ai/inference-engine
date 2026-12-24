//! Checks the statements of a graph against shapes (ADR 0025).
//!
//! The work goes shape by shape and not node by node. Focus nodes, values and results are
//! sorted rows, so no set of them is held in memory as a whole.
mod focus;
mod instances;
mod joined;
mod output;
mod pass;
mod plan;
mod results;
mod term_test;
#[cfg(test)]
mod tests;
mod validator;
mod values;
use output::Output;
use plan::{Check, Path, Plan, Target};
pub(crate) use results::ShapeResults;
use term_test::TermTest;
#[cfg_attr(not(test), expect(unused_imports))]
pub(crate) use validator::Validator;
