//! How the executor reads the tuples of a store.
use super::{Roots, TripleTermParts};
use std::{error::Error, future::Future};

/// A fallible, bounded cursor over an immutable snapshot's matching tuples.
pub trait TripleCursor: Send {
    /// Caller-owned exact RDF term identity; scoped blanks must remain distinct.
    type Term: Clone + Eq + Send + Sync;
    /// Read failures, including cancellation, must never become end of stream.
    type Error: Error + Send + Sync + 'static;
    /// Read at most one tuple. Drop must release/cancel the underlying read.
    fn next(&mut self)
    -> impl Future<Output = Result<Option<[Self::Term; 3]>, Self::Error>> + Send;
}

/// One immutable round view of selected assertions plus staged consequences.
///
/// Scans must be bounded and match every supplied term exactly. The view and
/// its cursors remain valid while the caller inserts into the separate store.
/// No ordering is required; set closure is independent of scan order. The first
/// retained proof can differ between orders and is not a canonical explanation.
pub trait TripleSource: Send + Sync {
    /// Exact term type, without lexical/value normalization by the executor.
    type Term: Clone + Eq + Send + Sync;
    /// Backend read error.
    type Error: Error + Send + Sync + 'static;
    /// Owned cursor, independent of subsequent store writes.
    type Cursor: TripleCursor<Term = Self::Term, Error = Self::Error>;
    /// Open a scan/probe; `None` is a wildcard in subject/predicate/object order.
    fn scan(
        &self,
        pattern: [Option<Self::Term>; 3],
    ) -> impl Future<Output = Result<Self::Cursor, Self::Error>> + Send;
    /// Open a scan in place of one that is not needed any more. `previous` is a cursor of
    /// this source.
    ///
    /// A source can use it to find rows near those that it read last. The default opens
    /// a new cursor.
    fn scan_again(
        &self,
        previous: Self::Cursor,
        pattern: [Option<Self::Term>; 3],
    ) -> impl Future<Output = Result<Self::Cursor, Self::Error>> + Send {
        drop(previous);
        self.scan(pattern)
    }
    /// Open a scan over only the rows that `earlier`, a previous snapshot of the
    /// same store, does not have. `None` means that this source cannot tell them
    /// apart, which is the default.
    ///
    /// The executor then finds new consequences by reading only new premises.
    /// Without it, each round applies every rule to the whole store again.
    /// The rows must be exact: leaving one out loses consequences.
    fn scan_added(
        &self,
        earlier: &Self,
        pattern: [Option<Self::Term>; 3],
    ) -> impl Future<Output = Result<Option<Self::Cursor>, Self::Error>> + Send {
        let _ = (earlier, pattern);
        async { Ok(None) }
    }
    /// Open a scan over the rows that a phase needs, if this source can tell them
    /// from the others. More rows than asked for are allowed, fewer are not. The
    /// default is `None`; the phase then reads every row.
    fn scan_roots(
        &self,
        roots: Roots,
    ) -> impl Future<Output = Result<Option<Self::Cursor>, Self::Error>> + Send {
        let _ = roots;
        async { Ok(None) }
    }
    /// What a term consists of, if it is a triple term. Only rules that look into triple
    /// terms ask. The components are terms of this source, which can be in no triple.
    ///
    /// The default is [`TripleTermParts::Unknown`], which ends such a run with
    /// [`UnknownTripleTerm`](super::ReasoningError::UnknownTripleTerm): no match is missed silently.
    fn triple_term(
        &self,
        term: &Self::Term,
    ) -> impl Future<Output = Result<TripleTermParts<Self::Term>, Self::Error>> + Send {
        let _ = term;
        async { Ok(TripleTermParts::Unknown) }
    }
}
