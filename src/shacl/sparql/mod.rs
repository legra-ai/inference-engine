//! Constraints that are SPARQL queries (SHACL 1.2 SPARQL Extensions, 19 November 2026).
mod component;
mod constraint;
mod message;
mod reader;
#[cfg(test)]
mod tests;

pub(crate) use constraint::{Ignored, IgnoredReason, QueryConstraint, QueryKind};
pub(crate) use message::{MessagePart, MessageTemplate};
pub(super) use reader::QueryReader;
