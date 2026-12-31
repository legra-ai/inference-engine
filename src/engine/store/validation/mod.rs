//! Checks the statements of a graph against shapes (ADR 0025).
//!
//! The work goes shape by shape and not node by node. Focus nodes, values and results are
//! sorted rows, so no set of them is held in memory as a whole.
mod answers;
mod by_types;
mod calculated;
mod closed;
mod compare;
mod conforming;
mod expressions;
mod failure;
mod focus;
mod inputs;
mod instances;
mod known;
mod languages;
mod layers;
mod lists;
mod matching;
mod members;
mod message;
mod node;
mod node_shapes;
mod numbers;
mod only_true;
mod output;
mod pass;
mod places;
mod plan;
mod prepared;
mod queries;
mod reach;
mod reifiers;
mod results;
mod shape_use;
mod switches;
mod term_test;
mod terms;
#[cfg(test)]
pub(super) mod tests;
mod unfollowed;
mod unique;
mod validator;
mod values;
use super::paths;
pub(super) use conforming::ConformingNodes;
pub(crate) use conforming::KnownConditions;
pub(crate) use inputs::{Hierarchy, InputShapes, InputShapesError};
pub(super) use instances::Sets;
use output::Output;
pub(crate) use plan::Basis;
use plan::{Check, Plan, Target};
pub(crate) use results::{SeverityCounts, ShapeResult, ShapeResults};
use term_test::TermTest;
pub(crate) use unfollowed::{Links, Unfollowed};
pub(crate) use validator::Validator;
