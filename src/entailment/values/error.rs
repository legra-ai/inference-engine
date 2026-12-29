use crate::{
    entailment::{EntailmentError, NumericValueError},
    reasoning::{LiteralCursorError, OccurrenceError},
};
use serde::{Deserialize, Serialize};
use std::{
    error::Error,
    fmt,
    num::{NonZeroU32, NonZeroU64},
};

/// Explicit bounds on the value-assignment countermodel search.
///
/// `resources` caps retained resources whose value is not fixed by a unique
/// minimal region with spare capacity; `named` caps distinct named values
/// retained for finite regions too small for every possible user; `models`
/// caps value assignments checked by matching; `inferred` caps novel entailed
/// datatype typings. Exhaustion is an error, never a verdict.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValueModelLimits {
    resources: NonZeroU32,
    named: NonZeroU32,
    models: NonZeroU64,
    inferred: NonZeroU64,
}
impl ValueModelLimits {
    /// For uses that search no value models.
    pub(in crate::entailment) const MINIMUM: Self = Self::new(
        NonZeroU32::MIN,
        NonZeroU32::MIN,
        NonZeroU64::MIN,
        NonZeroU64::MIN,
    );
    /// Select every bound explicitly.
    pub const fn new(
        resources: NonZeroU32,
        named: NonZeroU32,
        models: NonZeroU64,
        inferred: NonZeroU64,
    ) -> Self {
        Self {
            resources,
            named,
            models,
            inferred,
        }
    }
    pub(in crate::entailment) const fn resources(self) -> u32 {
        self.resources.get()
    }
    pub(in crate::entailment) const fn named(self) -> u32 {
        self.named.get()
    }
    pub(in crate::entailment) const fn models(self) -> u64 {
        self.models.get()
    }
    pub(in crate::entailment) const fn inferred(self) -> u64 {
        self.inferred.get()
    }
}

/// The value-assignment phase did not complete; no verdict follows.
#[derive(Debug)]
#[non_exhaustive]
pub enum ValueModelError<E> {
    /// A storage read or write failed.
    Storage(E),
    /// The attempt was cancelled.
    Cancelled,
    /// Recursive literal traversal failed.
    Traversal(OccurrenceError<E>),
    /// Reading a named literal value failed or exhausted its budget.
    Value(NumericValueError<E>),
    /// Matching one value model failed or exhausted its budget.
    Search(EntailmentError<NumericValueError<E>>),
    /// More resources need a value choice than `ValueModelLimits` retains.
    ResourceLimit,
    /// More distinct named values in tight finite regions than retained.
    NamedValueLimit,
    /// More value models than `ValueModelLimits` checks.
    ModelLimit,
    /// More novel entailed datatype typings than allowed.
    InferredLimit,
}
impl<E: fmt::Display> fmt::Display for ValueModelError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => write!(f, "value model storage failed: {error}"),
            Self::Cancelled => f.write_str("value model search cancelled"),
            Self::Value(error) => error.fmt(f),
            Self::Traversal(error) => error.fmt(f),
            Self::Search(error) => error.fmt(f),
            Self::ResourceLimit => f.write_str("value-choice resource limit exceeded"),
            Self::NamedValueLimit => f.write_str("named value limit exceeded"),
            Self::ModelLimit => f.write_str("value model limit exceeded"),
            Self::InferredLimit => f.write_str("entailed datatype typing limit exceeded"),
        }
    }
}
impl<E: Error + 'static> Error for ValueModelError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Storage(error) => Some(error),
            Self::Value(error) => Some(error),
            Self::Traversal(error) => Some(error),
            Self::Search(error) => Some(error),
            _ => None,
        }
    }
}

impl<T, E> From<LiteralCursorError<T, E>> for ValueModelError<E> {
    fn from(error: LiteralCursorError<T, E>) -> Self {
        match error {
            LiteralCursorError::Storage(error) | LiteralCursorError::Open { error, .. } => {
                Self::Storage(error)
            }
            LiteralCursorError::Traversal(error) => Self::Traversal(error),
        }
    }
}
