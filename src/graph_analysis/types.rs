//! Typed graph selection and incomplete-inspection errors.
use crate::reasoning::OccurrenceError;
use serde::{Deserialize, Serialize};
use std::{error::Error, fmt};

/// Exact graph selection; the default graph never aliases a checked named key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GraphSelection<N> {
    /// The one logical default graph, possibly empty.
    Default,
    /// An exact checked IRI or scoped blank graph-name key.
    Named(N),
}

/// Incomplete inspection; no Boolean semantic result is available on error.
#[derive(Debug)]
#[non_exhaustive]
pub enum GraphInspectionError<E> {
    /// Opening or reading the catalog/selected graph, or term access, failed.
    Storage(E),
    /// The immutable epoch was cancelled or superseded.
    Cancelled,
    /// The selected named graph is absent, rather than present and empty.
    MissingGraph,
    /// Another operation would exceed the explicit per-query work budget.
    StepLimit,
    /// Recursive occurrence traversal failed or exhausted its separate budgets.
    Occurrence(OccurrenceError<E>),
}
impl<E: fmt::Display> fmt::Display for GraphInspectionError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => write!(f, "graph inspection storage failed: {error}"),
            Self::Cancelled => f.write_str("graph inspection cancelled"),
            Self::MissingGraph => f.write_str("selected named graph is absent"),
            Self::StepLimit => f.write_str("graph inspection operation budget exceeded"),
            Self::Occurrence(error) => write!(f, "graph occurrence traversal failed: {error}"),
        }
    }
}
impl<E: Error + 'static> Error for GraphInspectionError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Storage(error) => Some(error),
            Self::Occurrence(error) => Some(error),
            _ => None,
        }
    }
}
