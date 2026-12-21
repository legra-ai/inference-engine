use crate::{
    entailment::values::{Quotient, QuotientSource},
    reasoning::{Inference, ReasoningStore, TripleCursor, TripleSource},
};

/// The source closure under one case's equalities plus the case's own tuples.
///
/// Reads go to the frozen closure through representatives and to the case
/// scratch; writes go to the case scratch only, so no closure is copied.
pub(super) struct CaseOverlay<'a, 'p, S: TripleSource, D, K> {
    pub parent: &'p mut D,
    pub closure: &'a S,
    pub quotient: &'a Quotient<S::Term>,
    pub case: K,
}
impl<'a, S, D, K> ReasoningStore for CaseOverlay<'a, '_, S, D, K>
where
    S: TripleSource,
    D: ReasoningStore<Term = S::Term, Error = S::Error>,
    K: ReasoningStore<Term = S::Term, Error = S::Error>,
{
    type Term = S::Term;
    type Error = S::Error;
    type Snapshot = CaseView<'a, S, K::Snapshot>;
    async fn resolve_iri(&mut self, iri: &str) -> Result<S::Term, S::Error> {
        let term = self.parent.resolve_iri(iri).await?;
        Ok(self.quotient.representative(&term).clone())
    }
    async fn snapshot(&mut self) -> Result<Self::Snapshot, S::Error> {
        Ok(CaseView {
            closure: QuotientSource {
                source: self.closure,
                quotient: self.quotient,
            },
            added: self.case.snapshot().await?,
        })
    }
    async fn contains(&mut self, triple: &[S::Term; 3]) -> Result<bool, S::Error> {
        let closure = QuotientSource {
            source: self.closure,
            quotient: self.quotient,
        };
        let mut rows = closure.scan(triple.clone().map(Some)).await?;
        if rows.next().await?.is_some() {
            return Ok(true);
        }
        self.case.contains(triple).await
    }
    async fn insert_inferred(&mut self, inference: Inference<S::Term>) -> Result<bool, S::Error> {
        if self.contains(&inference.triple).await? {
            return Ok(false);
        }
        self.case.insert_inferred(inference).await
    }
    fn is_cancelled(&self) -> bool {
        self.parent.is_cancelled()
    }
}

/// One frozen view of a case: the closure's rows, then the case's own.
pub(super) struct CaseView<'a, S: TripleSource, K> {
    closure: QuotientSource<'a, S>,
    added: K,
}
impl<'a, S, K> TripleSource for CaseView<'a, S, K>
where
    S: TripleSource,
    K: TripleSource<Term = S::Term, Error = S::Error>,
{
    type Term = S::Term;
    type Error = S::Error;
    type Cursor = CaseCursor<<QuotientSource<'a, S> as TripleSource>::Cursor, K::Cursor>;
    async fn scan(&self, pattern: [Option<S::Term>; 3]) -> Result<Self::Cursor, S::Error> {
        Ok(CaseCursor {
            closure: Some(self.closure.scan(pattern.clone()).await?),
            added: self.added.scan(pattern).await?,
        })
    }
    // Every view of a case has the same frozen closure under the same equalities.
    async fn scan_added(
        &self,
        earlier: &Self,
        pattern: [Option<S::Term>; 3],
    ) -> Result<Option<Self::Cursor>, S::Error> {
        let added = self.added.scan_added(&earlier.added, pattern).await?;
        Ok(added.map(|added| CaseCursor {
            closure: None,
            added,
        }))
    }
}

pub(super) struct CaseCursor<C, K> {
    closure: Option<C>,
    added: K,
}
impl<C, K> TripleCursor for CaseCursor<C, K>
where
    C: TripleCursor,
    K: TripleCursor<Term = C::Term, Error = C::Error>,
{
    type Term = C::Term;
    type Error = C::Error;
    async fn next(&mut self) -> Result<Option<[C::Term; 3]>, C::Error> {
        if let Some(rows) = self.closure.as_mut() {
            if let Some(row) = rows.next().await? {
                return Ok(Some(row));
            }
            self.closure = None;
        }
        self.added.next().await
    }
}
