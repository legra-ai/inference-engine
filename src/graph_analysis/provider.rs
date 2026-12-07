//! Caller-owned immutable dataset and graph catalog capabilities.
use crate::{entailment::EntailmentTerms, reasoning::TripleSource};
use std::{error::Error, future::Future};

/// Fallible bounded cursor over checked named-graph keys, including empty graphs.
///
/// Duplicate physical entries may repeat the same logical name; this interface
/// never supplies a unique cardinality. Drop releases the underlying read.
pub trait GraphNameCursor: Send {
    /// Checked IRI or scoped blank-node identity, never an arbitrary RDF term.
    type Name: Clone + Eq + Send + Sync;
    /// Backend read failure; errors must never become successful EOF.
    type Error: Error + Send + Sync + 'static;
    /// Return at most one catalog entry without buffering the catalog.
    fn next(&mut self) -> impl Future<Output = Result<Option<Self::Name>, Self::Error>> + Send;
}

/// One caller-owned immutable dataset epoch with independent graph existence.
///
/// Catalog, views, cursors and term access share exact identity and snapshot
/// scope. Names are checked IRIs/scoped blanks, with bounded clones; adapters
/// own standard-RDF admission and reject unsupported terms. These are provider
/// obligations, not facts proven by an inspector. No method may materialize a
/// dataset, graph or dictionary. Views remain stable for every opened cursor.
pub trait DatasetSnapshot: EntailmentTerms {
    /// Checked graph-name identity in this dataset, separate from arbitrary terms.
    type GraphName: Clone + Eq + Send + Sync;
    /// Immutable view of exactly one selected logical graph.
    type Graph: TripleSource<Term = Self::Term, Error = Self::Error>;
    /// Streaming catalog independent of quad occurrence, retaining empty graphs.
    type Names: GraphNameCursor<Name = Self::GraphName, Error = Self::Error>;
    /// Open the complete named catalog; it never includes a synthetic default name.
    fn named_graphs(&self) -> impl Future<Output = Result<Self::Names, Self::Error>> + Send;
    /// Open the dataset's logical default graph, even when it has no triples.
    fn default_graph(&self) -> impl Future<Output = Result<Self::Graph, Self::Error>> + Send;
    /// Open an exact named graph; `None` means absent, `Some(empty)` means present.
    /// A name's graph selection is independent of the default and other graphs.
    fn named_graph(
        &self,
        name: &Self::GraphName,
    ) -> impl Future<Output = Result<Option<Self::Graph>, Self::Error>> + Send;
}
