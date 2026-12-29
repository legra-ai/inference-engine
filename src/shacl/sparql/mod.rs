//! Constraints that are SPARQL queries (SHACL 1.2 SPARQL Extensions, 19 November 2026).
mod component;
mod constraint;
mod expression;
mod message;
mod reader;
#[cfg(test)]
mod tests;

pub(crate) use constraint::{Ignored, IgnoredReason, QueryBody, QueryConstraint, QueryKind};
pub(crate) use message::MessageTemplate;
pub(super) use reader::QueryReader;
