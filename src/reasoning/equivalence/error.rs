//! Why a run with representatives ends without a result.
use crate::reasoning::{EqualityConflict, ReasoningError};
use std::{error::Error, fmt};

/// Failure of the entire attempt; any staged output must remain unpublished.
#[derive(Debug)]
#[non_exhaustive]
pub enum RepresentativeError<T, E> {
    /// As for a run without representatives.
    Reasoning(ReasoningError<E>),
    /// The facts make two terms equal that cannot be equal.
    Conflict(EqualityConflict<T>),
    /// The facts make two terms equal of which a rule names one, and the other is also
    /// named in a rule or has a value. One term cannot represent both.
    FixedTerms([T; 2]),
}
impl<T, E> From<ReasoningError<E>> for RepresentativeError<T, E> {
    fn from(error: ReasoningError<E>) -> Self {
        Self::Reasoning(error)
    }
}
impl<T, E: fmt::Display> fmt::Display for RepresentativeError<T, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Reasoning(error) => error.fmt(f),
            Self::Conflict(_) => ReasoningError::<E>::Inconsistent.fmt(f),
            Self::FixedTerms(_) => {
                f.write_str("the facts make terms equal that the rules tell apart")
            }
        }
    }
}
impl<T: fmt::Debug, E: Error + 'static> Error for RepresentativeError<T, E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Reasoning(error) => error.source(),
            _ => None,
        }
    }
}
