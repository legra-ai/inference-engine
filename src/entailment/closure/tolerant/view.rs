use crate::reasoning::{TripleCursor, TripleSource, TripleTermParts};
use std::sync::Arc;

/// A graph without the assertions that no interpretation satisfies.
///
/// Rules read this view, so those assertions have no consequences.
pub(super) struct SoundView<S: TripleSource> {
    pub graph: S,
    // bounded: pairs of mapped datatypes of the finite catalogue.
    pub refuted: Arc<[[S::Term; 3]]>,
}
impl<S: TripleSource> SoundView<S> {
    fn cursor(&self, rows: S::Cursor) -> SoundCursor<S::Cursor> {
        SoundCursor {
            rows,
            refuted: self.refuted.clone(),
        }
    }
}
impl<S: TripleSource> TripleSource for SoundView<S> {
    type Term = S::Term;
    type Error = S::Error;
    type Cursor = SoundCursor<S::Cursor>;
    async fn scan(&self, pattern: [Option<S::Term>; 3]) -> Result<Self::Cursor, S::Error> {
        Ok(self.cursor(self.graph.scan(pattern).await?))
    }
    async fn scan_again(
        &self,
        previous: Self::Cursor,
        pattern: [Option<S::Term>; 3],
    ) -> Result<Self::Cursor, S::Error> {
        Ok(self.cursor(self.graph.scan_again(previous.rows, pattern).await?))
    }
    // The assertions to hide are known before the first view.
    async fn scan_added(
        &self,
        earlier: &Self,
        pattern: [Option<S::Term>; 3],
    ) -> Result<Option<Self::Cursor>, S::Error> {
        let added = self.graph.scan_added(&earlier.graph, pattern).await?;
        Ok(added.map(|rows| self.cursor(rows)))
    }
    async fn triple_term(&self, term: &S::Term) -> Result<TripleTermParts<S::Term>, S::Error> {
        self.graph.triple_term(term).await
    }
}

pub(super) struct SoundCursor<C: TripleCursor> {
    rows: C,
    refuted: Arc<[[C::Term; 3]]>,
}
impl<C: TripleCursor> TripleCursor for SoundCursor<C> {
    type Term = C::Term;
    type Error = C::Error;
    async fn next(&mut self) -> Result<Option<[C::Term; 3]>, C::Error> {
        loop {
            match self.rows.next().await? {
                Some(row) if self.refuted.contains(&row) => {}
                row => return Ok(row),
            }
        }
    }
}
