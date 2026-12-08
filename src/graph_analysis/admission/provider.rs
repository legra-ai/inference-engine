//! Immutable declaration input and exclusive indexed candidate storage.
use crate::reasoning::TripleSource;
use std::{error::Error, future::Future};
type DeclarationRead<N, G, E> = Result<Option<(N, G)>, E>;

/// Fallible raw declarations; repeated names retain independent graph views.
pub trait GraphDeclarationCursor: Send {
    /// Checked graph-name identity with bounded clone cost.
    type Name: Clone + Eq + Send + Sync;
    /// Independently readable immutable graph declaration.
    type Graph: TripleSource<Error = Self::Error>;
    /// Read failure, never successful EOF.
    type Error: Error + Send + Sync + 'static;
    /// Read one declaration, including empty graphs, without buffering the catalog.
    fn next(
        &mut self,
    ) -> impl Future<Output = DeclarationRead<Self::Name, Self::Graph, Self::Error>> + Send;
}
/// One stable raw dataset epoch in one checked exact RDF identity domain.
///
/// Names and terms are bounded handles; views share blank scope and identity.
/// Stability is a provider premise, not a currentness/publication protocol.
pub trait DatasetDeclarations: Send + Sync {
    /// Checked IRI or scoped blank name; distinct from the default graph.
    type Name: Clone + Eq + Send + Sync;
    /// Exact RDF identity, never datatype-value equality or graph-local blank labels.
    type Term: Clone + Eq + Send + Sync;
    /// Immutable graph view; physical duplicates are permitted.
    type Graph: TripleSource<Term = Self::Term, Error = Self::Error>;
    /// Complete declaration stream, independent of triple occurrence.
    type Cursor: GraphDeclarationCursor<Name = Self::Name, Graph = Self::Graph, Error = Self::Error>;
    /// Provider failure.
    type Error: Error + Send + Sync + 'static;
    /// Open the single logical default graph, even when empty.
    fn default_graph(&self) -> impl Future<Output = Result<Self::Graph, Self::Error>> + Send;
    /// Open all named declarations; repeated names are permitted before admission.
    fn named_graphs(&self) -> impl Future<Output = Result<Self::Cursor, Self::Error>> + Send;
    /// Cancellation; awaited operations must also support backend cancellation.
    fn is_cancelled(&self) -> bool;
}
/// Indexed lookup or fresh empty graph creation result.
pub struct GraphEntry<S> {
    /// Stable bounded graph-slot handle.
    pub slot: S,
    /// Whether this operation created a fresh catalog slot.
    pub is_new: bool,
    /// Sealed distinct triple count of an existing slot, zero for a new slot.
    pub unique_triples: u64,
}
/// Exact membership plus an atomic per-declaration ordinal mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberMark {
    /// Not a member of the first graph declaration.
    Absent,
    /// First appearance of this canonical member in the current declaration.
    First,
    /// Already marked by the current declaration ordinal.
    Repeated,
}
/// Caller-owned indexed/spillable output candidate and membership marks.
///
/// No graph-sized memory, hash-only identity proof, or whole-graph transaction
/// buffers are permitted. Operations atomically update bounded indexed records.
/// Begin atomically acquires fresh exclusive state or acquires none. Errors poison
/// the attempt: only abort may follow. Seal transfers an isolated provisional
/// candidate, not publication authority; abort can invalidate it until returned
/// by the coordinator. Abort has explicit native cleanup I/O/transaction limits.
/// Future drop requires caller transaction abort; no asynchronous Drop is assumed.
pub trait DatasetSetStore<N, T>: Send {
    /// Bounded graph identifier.
    type Slot: Send;
    /// Isolated candidate handle; no graph-sized owned collection.
    type Candidate: Send;
    /// Storage/cleanup failure.
    type Error: Error + Send + Sync + 'static;
    /// Acquire fresh exclusive staging state.
    fn begin(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// Lookup or create one exact graph-name slot; None selects the default.
    fn entry(
        &mut self,
        name: Option<&N>,
    ) -> impl Future<Output = Result<GraphEntry<Self::Slot>, Self::Error>> + Send;
    /// Insert an exact triple idempotently, returning true only for a novel member.
    fn insert(
        &mut self,
        slot: &Self::Slot,
        triple: &[T; 3],
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
    /// Seal the first declaration's checked distinct count after complete EOF.
    fn seal_graph(
        &mut self,
        slot: &Self::Slot,
        count: u64,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// Probe membership and atomically mark a canonical member with nonzero ordinal.
    fn mark(
        &mut self,
        slot: &Self::Slot,
        ordinal: u64,
        triple: &[T; 3],
    ) -> impl Future<Output = Result<MemberMark, Self::Error>> + Send;
    /// Seal the complete isolated candidate; publication remains caller-owned.
    fn seal(&mut self) -> impl Future<Output = Result<Self::Candidate, Self::Error>> + Send;
    /// Discard/release all attempt state, including failed or provisional sealing.
    fn abort(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send;
}
