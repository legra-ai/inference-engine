//! Cross-domain identity and caller-indexed search state.
use super::IdentityModel;
use crate::graph_analysis::DatasetSnapshot;
use std::{error::Error, future::Future};

/// A completed exact atomic comparison and its total identity bytes read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdentityComparison {
    /// Exact RDF atomic identity equality, not datatype value equality.
    pub equal: bool,
    /// Exact source plus target identity bytes consumed by this comparison.
    /// Read work is representation-specific and includes native framing bytes.
    pub bytes: u64,
}
/// Three operations connecting independently typed immutable term domains.
///
/// Snapshots are admitted to the explicitly selected identity model before use.
/// Keys have bounded clones; name projections preserve their exact term key.
/// Fixed comparisons stream complete requested identities through EOF within
/// `remaining_bytes`, or fail; mismatching prefixes do not hide a late read error.
/// Scope belongs to within-snapshot blank identity, not cross-domain label equality.
/// Unsupported classes, malformed identities and byte exhaustion are errors.
pub trait IdentityBridge<L: DatasetSnapshot, R: DatasetSnapshot>: Send + Sync {
    /// Bridge/read refusal, distinct from a completed inequality.
    type Error: Error + Send + Sync + 'static;
    /// Project a checked source graph name into its own term domain.
    fn source_name_term(
        &self,
        name: &L::GraphName,
    ) -> impl Future<Output = Result<L::Term, Self::Error>> + Send;
    /// Project a checked target graph name into its own term domain.
    fn target_name_term(
        &self,
        name: &R::GraphName,
    ) -> impl Future<Output = Result<R::Term, Self::Error>> + Send;
    /// Compare supported nonblank, non-triple atomics under the selected model.
    /// No interning, value coercion, hash-only proof or revision conversion occurs.
    fn same_fixed_atomic(
        &self,
        model: IdentityModel,
        source: &L::Term,
        target: &R::Term,
        remaining_bytes: u64,
    ) -> impl Future<Output = Result<IdentityComparison, Self::Error>> + Send;
}
/// Exclusive caller-owned indexed/spillable blank indexes, bindings and frames.
///
/// This is graph-sized state: implementations must not retain it in graph-sized
/// memory. Source/target indexes deduplicate exact keys and assign stable contiguous
/// ordinals starting at zero. Frame values are the next target ordinal to try.
/// Bind/unbind atomically update forward AND inverse indexes, enforcing bijection.
/// A failed operation poisons the attempt; only finalize may subsequently run.
/// Begin atomically acquires a fresh exclusive attempt or leaves none acquired.
/// Finalize releases/discards all attempt state and can itself fail.
/// Dropping the caller's operation future requires transaction abort by the caller;
/// no async Drop or background successful cleanup is assumed.
pub trait IsomorphismScratch<S, T>: Send {
    /// Scratch/read/write/cleanup failure.
    type Error: Error + Send + Sync + 'static;
    /// Begin a fresh exclusive attempt, with empty indexes/bindings/frames.
    fn begin(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// Finalize/discard this attempt, including after a poisoned operation.
    fn finalize(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// Idempotently index one exact source blank.
    fn insert_source(&mut self, key: &S) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// Idempotently index one exact target blank.
    fn insert_target(&mut self, key: &T) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// Distinct indexed source and target blank counts, with checked overflow.
    fn counts(&mut self) -> impl Future<Output = Result<(u64, u64), Self::Error>> + Send;
    /// Read one source blank by stable ordinal.
    fn source_at(
        &mut self,
        ordinal: u64,
    ) -> impl Future<Output = Result<Option<S>, Self::Error>> + Send;
    /// Read one target blank by stable ordinal.
    fn target_at(
        &mut self,
        ordinal: u64,
    ) -> impl Future<Output = Result<Option<T>, Self::Error>> + Send;
    /// Lookup the current target binding for one source blank.
    fn forward(&mut self, key: &S) -> impl Future<Output = Result<Option<T>, Self::Error>> + Send;
    /// Lookup the current source binding for one target blank.
    fn inverse(&mut self, key: &T) -> impl Future<Output = Result<Option<S>, Self::Error>> + Send;
    /// Atomically insert an unused source/target pair in both binding indexes.
    fn bind(
        &mut self,
        source: &S,
        target: &T,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// Atomically remove exactly this existing binding from both indexes.
    fn unbind(
        &mut self,
        source: &S,
        target: &T,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// Read a depth's next candidate ordinal; missing frame means zero.
    fn next_candidate(
        &mut self,
        depth: u64,
    ) -> impl Future<Output = Result<u64, Self::Error>> + Send;
    /// Persist a depth's next candidate ordinal; zero resets a reused frame.
    fn set_next_candidate(
        &mut self,
        depth: u64,
        next: u64,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}
