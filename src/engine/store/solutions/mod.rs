//! Evaluates SPARQL queries that run once for each of many starts.
//!
//! A start gives values to some variables, as a focus node does for a query in a shapes graph.
//! A query does not run in a loop over the starts. Each part of it has the solutions of all
//! starts together, as sorted rows with the place of the start, and is a pass or a few over them.
mod ask;
mod bag;
mod calculate;
mod construct;
mod evaluation;
mod filters;
mod frame;
mod grouping;
mod join;
mod links;
mod naming;
mod optional;
mod order;
mod plan;
mod plan_construct;
mod plan_grouping;
mod query;
mod ranks;
mod rows;
mod select;
mod slices;
mod slot;
mod starts;
#[cfg(test)]
mod tests;
mod translate;
mod unsupported;

pub(crate) use query::PreparedQuery;
pub(super) use query::{SolutionReader, Solutions, Statements};
pub(super) use starts::Starts;
pub(crate) use unsupported::UnsupportedQuery;
