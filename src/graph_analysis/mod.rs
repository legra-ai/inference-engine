//! Snapshot-bound graph/catalog inspection with bounded full-EOF queries.
//! See ADR 0002 for exact identity, adapter obligations and conformance limits.
mod inspect;
mod provider;
mod types;
pub use inspect::GraphInspector;
pub use provider::{DatasetSnapshot, GraphNameCursor};
pub use types::{GraphInspectionError, GraphSelection};
#[cfg(test)]
mod tests;

pub mod isomorphism;

/// Bounded admission of explicit graph declarations.
pub mod admission;
