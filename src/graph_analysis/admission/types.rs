//! Checked work limits and typed completion failures.
use std::{error::Error, fmt, num::NonZeroU64};
/// Global charged-call work cap, including reserved terminal operations.
#[derive(Clone, Copy, Debug)]
pub struct AdmissionLimits {
    work: NonZeroU64,
}
impl AdmissionLimits {
    /// Set a nonzero cap; fewer than three calls refuses before acquiring state.
    pub const fn new(work: NonZeroU64) -> Self {
        Self { work }
    }
    /// Configured total operation allowance.
    pub const fn work(self) -> NonZeroU64 {
        self.work
    }
}
/// Incomplete admission or a completely observed conflicting name declaration.
#[derive(Debug)]
#[non_exhaustive]
pub enum AdmissionError<S, W> {
    /// Source cursor/open failure.
    Source(S),
    /// Candidate/index operation failure.
    Storage(W),
    /// The same name declares different exact triple sets.
    ConflictingNamedGraph,
    /// Cancellation suppresses a successful candidate.
    Cancelled,
    /// Configured operation work exhausted.
    WorkLimit,
    /// Declaration ordinal or distinct count cannot be represented.
    CounterOverflow,
    /// An adapter violated the fresh indexed-state contract.
    ProviderInvariant,
    /// Abort failed; the original failure remains available for diagnosis.
    Cleanup {
        /// Failure that required abort.
        prior: Box<Self>,
        /// Cleanup failure.
        error: W,
    },
}
impl<S: fmt::Display, W: fmt::Display> fmt::Display for AdmissionError<S, W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(e) => write!(f, "admission source: {e}"),
            Self::Storage(e) => write!(f, "admission storage: {e}"),
            Self::ConflictingNamedGraph => f.write_str("conflicting named graph declarations"),
            Self::Cancelled => f.write_str("admission cancelled"),
            Self::WorkLimit => f.write_str("admission work limit"),
            Self::CounterOverflow => f.write_str("admission counter overflow"),
            Self::ProviderInvariant => f.write_str("admission provider invariant"),
            Self::Cleanup { prior, error } => {
                write!(f, "admission cleanup: {error}; original: {prior}")
            }
        }
    }
}
impl<S: Error + 'static, W: Error + 'static> Error for AdmissionError<S, W> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Source(e) => Some(e),
            Self::Storage(e) => Some(e),
            Self::Cleanup { prior, .. } => Some(prior.as_ref()),
            _ => None,
        }
    }
}
