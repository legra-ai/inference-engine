//! Which rules can read what other rules conclude.

mod acyclic;
mod graph;
mod overlap;
mod templates;

pub use graph::{Dependency, DependencyGraph, DependencyKind};
