use super::values::ValueError;
use crate::{
    entailment::EntailmentTerms,
    reasoning::{TripleCursor, TripleSource},
};

pub(in crate::entailment) struct Access<'a, A>(pub &'a A);
impl<A: EntailmentTerms> EntailmentTerms for Access<'_, A> {
    type Term = A::Term;
    type Error = ValueError<A::Error>;
    async fn is_blank(&self, term: &A::Term) -> Result<bool, Self::Error> {
        self.0.is_blank(term).await.map_err(ValueError::Storage)
    }
    async fn triple_term(&self, term: &A::Term) -> Result<Option<[A::Term; 3]>, Self::Error> {
        self.0.triple_term(term).await.map_err(ValueError::Storage)
    }
    fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }
}
pub(in crate::entailment) struct Graph<'a, S>(pub &'a S);
pub(in crate::entailment) struct Cursor<C>(C);
impl<C: TripleCursor> TripleCursor for Cursor<C> {
    type Term = C::Term;
    type Error = ValueError<C::Error>;
    async fn next(&mut self) -> Result<Option<[Self::Term; 3]>, Self::Error> {
        self.0.next().await.map_err(ValueError::Storage)
    }
}
impl<S: TripleSource> TripleSource for Graph<'_, S> {
    type Term = S::Term;
    type Error = ValueError<S::Error>;
    type Cursor = Cursor<S::Cursor>;
    async fn scan(&self, probe: [Option<Self::Term>; 3]) -> Result<Self::Cursor, Self::Error> {
        self.0
            .scan(probe)
            .await
            .map(Cursor)
            .map_err(ValueError::Storage)
    }
}
