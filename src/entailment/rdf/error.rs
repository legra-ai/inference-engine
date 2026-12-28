use crate::{
    entailment::{EntailmentError, NumericValueError, ValueModelError},
    reasoning::{Rdfs12SourceError, TermOccurrence},
};
use std::{error::Error, fmt};

/// Aborted RDF entailment attempt; discard the scratch store and report no verdict.
#[derive(Debug)]
#[non_exhaustive]
pub enum Rdf12EntailmentError<T, E> {
    /// Literal, axiom, typing, traversal, conflict or storage failure.
    Preparation(Rdfs12SourceError<T, E>),
    /// Term metadata access failed during admission.
    Metadata {
        /// Exact appearance whose metadata could not be read.
        occurrence: TermOccurrence<T>,
        /// Backend failure.
        error: E,
    },
    /// Consistent target matching failed or exhausted a budget.
    Search(EntailmentError<E>),
    /// Value-aware matching under selected datatypes failed or exhausted a budget.
    SelectedSearch(EntailmentError<NumericValueError<E>>),
    /// The value-assignment countermodel search failed or exhausted a budget.
    ValueModels(ValueModelError<E>),
    /// Counters cannot represent the bounded work.
    CounterOverflow,
}
impl<T, E> From<Rdfs12SourceError<T, E>> for Rdf12EntailmentError<T, E> {
    fn from(error: Rdfs12SourceError<T, E>) -> Self {
        Self::Preparation(error)
    }
}
impl<T, E: fmt::Display> fmt::Display for Rdf12EntailmentError<T, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Preparation(error) => error.fmt(f),
            Self::Metadata { error, .. } => write!(f, "RDF admission metadata failed: {error}"),
            Self::Search(error) => error.fmt(f),
            Self::SelectedSearch(error) => error.fmt(f),
            Self::ValueModels(error) => error.fmt(f),
            Self::CounterOverflow => f.write_str("RDF entailment counter capacity exceeded"),
        }
    }
}
impl<T: fmt::Debug + 'static, E: Error + 'static> Error for Rdf12EntailmentError<T, E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Preparation(error) => Some(error),
            Self::Metadata { error, .. } => Some(error),
            Self::Search(error) => Some(error),
            Self::SelectedSearch(error) => Some(error),
            Self::ValueModels(error) => Some(error),
            Self::CounterOverflow => None,
        }
    }
}
