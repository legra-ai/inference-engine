//! Which rules can read what other rules conclude.

mod acyclic;
#[cfg(all(test, feature = "engine"))]
mod combined_tests;
mod graph;
#[cfg(feature = "engine")]
mod growth;
#[cfg(feature = "engine")]
mod growth_any;
#[cfg(feature = "engine")]
mod growth_limits;
#[cfg(feature = "engine")]
mod growth_paths;
#[cfg(all(test, feature = "engine"))]
mod growth_tests;
#[cfg(feature = "engine")]
mod growth_values;
mod overlap;
mod reads;
mod templates;

pub use graph::{Dependency, DependencyGraph, DependencyKind};
#[cfg(feature = "engine")]
pub(crate) use growth::Growth;
