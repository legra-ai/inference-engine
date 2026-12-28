//! Explicit identity selection, global budgets and incomplete-search errors.
use std::{
    error::Error,
    fmt,
    num::{NonZeroU32, NonZeroU64},
};

/// Admitted RDF identity domain, selected without automatic revision coercion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentityModel {
    /// RDF 1.1, with caller-selected permitted language-tag normalization.
    Rdf11,
    /// RDF 1.2, including recursive triple terms and directional literals.
    Rdf12,
}
/// Global operation limits, independent of graph/blank cardinality.
#[derive(Clone, Copy, Debug)]
pub struct IsomorphismLimits {
    pub(super) steps: u64,
    pub(super) bytes: u64,
    pub(super) depth: u32,
}
impl IsomorphismLimits {
    /// Bound all calls/transitions, exact identity bytes, and term-edge depth.
    /// One finalize operation is reserved before begin; fewer than two steps
    /// refuses before acquiring scratch. Limits never stand for non-isomorphism.
    pub const fn new(
        steps: NonZeroU64,
        identity_bytes: NonZeroU64,
        term_depth: NonZeroU32,
    ) -> Self {
        Self {
            steps: steps.get(),
            bytes: identity_bytes.get(),
            depth: term_depth.get(),
        }
    }
}
/// No semantic Boolean is available after an incomplete search.
#[derive(Debug)]
#[non_exhaustive]
pub enum IsomorphismError<L, R, B, W> {
    /// Source snapshot read failure.
    Source(L),
    /// Target snapshot read failure.
    Target(R),
    /// Cross-domain identity failure, including incomplete payload comparison.
    Identity(B),
    /// Indexed scratch failure; the attempt is poisoned.
    Scratch(W),
    /// Either immutable snapshot was cancelled or superseded.
    Cancelled,
    /// Global operation limit reached.
    StepLimit,
    /// Bridge reported more identity bytes than its remaining budget.
    IdentityByteLimit,
    /// Supported term-edge depth exceeded.
    TermDepth,
    /// Counters cannot represent the next finite operation.
    CounterOverflow,
    /// Catalog, ordinal or binding relations violate their provider contract.
    ProviderInvariant,
    /// A triple term was encountered under the RDF 1.1 identity contract.
    UnsupportedModel,
    /// Finalization failed; retain any prior incomplete-search error.
    Cleanup {
        /// Original operation failure, absent if cleanup suppressed a Boolean.
        prior: Option<Box<Self>>,
        /// Finalization failure.
        error: W,
    },
}
impl<L: fmt::Display, R: fmt::Display, B: fmt::Display, W: fmt::Display> fmt::Display
    for IsomorphismError<L, R, B, W>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(e) => write!(f, "isomorphism source failed: {e}"),
            Self::Target(e) => write!(f, "isomorphism target failed: {e}"),
            Self::Identity(e) => write!(f, "isomorphism identity failed: {e}"),
            Self::Scratch(e) => write!(f, "isomorphism scratch failed: {e}"),
            Self::Cleanup { error, .. } => write!(f, "isomorphism finalization failed: {error}"),
            Self::Cancelled => f.write_str("isomorphism snapshot cancelled"),
            Self::StepLimit => f.write_str("isomorphism work limit exceeded"),
            Self::IdentityByteLimit => f.write_str("isomorphism identity byte limit exceeded"),
            Self::TermDepth => f.write_str("isomorphism term depth exceeded"),
            Self::CounterOverflow => f.write_str("isomorphism counter overflow"),
            Self::ProviderInvariant => f.write_str("isomorphism provider invariant violated"),
            Self::UnsupportedModel => f.write_str("term outside selected RDF identity model"),
        }
    }
}
impl<L: Error + 'static, R: Error + 'static, B: Error + 'static, W: Error + 'static> Error
    for IsomorphismError<L, R, B, W>
{
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Source(error) => Some(error),
            Self::Target(error) => Some(error),
            Self::Identity(error) => Some(error),
            Self::Scratch(error) => Some(error),
            Self::Cleanup {
                prior: Some(prior), ..
            } => Some(prior.as_ref()),
            Self::Cleanup { prior: None, error } => Some(error),
            _ => None,
        }
    }
}
