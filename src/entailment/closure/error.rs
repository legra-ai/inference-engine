use crate::{
    entailment::ValueModelError,
    reasoning::{Rdfs12SourceError, ReasoningError},
};
use std::{error::Error, fmt};

/// Aborted closure attempt; discard the store.
#[derive(Debug)]
#[non_exhaustive]
pub enum Rdfs12ClosureError<T, E> {
    /// Literal, axiom, typing, rule, traversal, cancellation or storage failure.
    Preparation(Rdfs12SourceError<T, E>),
    /// The datatype survey failed or exhausted a budget.
    Values(ValueModelError<E>),
    /// The source asserts a triple with a literal subject. That is generalized
    /// RDF, not an RDF graph.
    GeneralizedSource {
        /// The asserted triple.
        triple: [T; 3],
    },
    /// Counters cannot represent the bounded work.
    CounterOverflow,
}
impl<T, E> From<Rdfs12SourceError<T, E>> for Rdfs12ClosureError<T, E> {
    fn from(error: Rdfs12SourceError<T, E>) -> Self {
        Self::Preparation(error)
    }
}
impl<T, E> From<ReasoningError<E>> for Rdfs12ClosureError<T, E> {
    fn from(error: ReasoningError<E>) -> Self {
        Self::Preparation(error.into())
    }
}
impl<T, E> From<ValueModelError<E>> for Rdfs12ClosureError<T, E> {
    fn from(error: ValueModelError<E>) -> Self {
        match error {
            ValueModelError::Cancelled => ReasoningError::Cancelled.into(),
            ValueModelError::Storage(error) => ReasoningError::Storage(error).into(),
            error => Self::Values(error),
        }
    }
}
impl<T, E: fmt::Display> fmt::Display for Rdfs12ClosureError<T, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Preparation(error) => error.fmt(f),
            Self::Values(error) => error.fmt(f),
            Self::GeneralizedSource { .. } => {
                f.write_str("the source asserts a triple with a literal subject")
            }
            Self::CounterOverflow => f.write_str("RDFS closure counter capacity exceeded"),
        }
    }
}
impl<T: fmt::Debug + 'static, E: Error + 'static> Error for Rdfs12ClosureError<T, E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Preparation(error) => Some(error),
            Self::Values(error) => Some(error),
            Self::GeneralizedSource { .. } | Self::CounterOverflow => None,
        }
    }
}
