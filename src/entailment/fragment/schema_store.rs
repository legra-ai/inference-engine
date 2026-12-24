use crate::{
    entailment::IriTermAccess,
    reasoning::{Inference, MalformedList, ReasoningStore, RuleConstant},
};

/// One borrowed store and accessor; no graph or dictionary is copied.
pub(super) struct CancelledStore<'a, S, A> {
    pub store: &'a mut S,
    pub access: &'a A,
}
impl<S, A> ReasoningStore for CancelledStore<'_, S, A>
where
    S: ReasoningStore,
    A: IriTermAccess<Term = S::Term, Error = S::Error>,
{
    type Term = S::Term;
    type Error = S::Error;
    type Snapshot = S::Snapshot;
    async fn resolve_iri(&mut self, iri: &str) -> Result<Self::Term, Self::Error> {
        self.store.resolve_iri(iri).await
    }
    async fn resolve_constant(
        &mut self,
        constant: &RuleConstant,
    ) -> Result<Option<Self::Term>, Self::Error> {
        self.store.resolve_constant(constant).await
    }
    async fn snapshot(&mut self) -> Result<Self::Snapshot, Self::Error> {
        self.store.snapshot().await
    }
    async fn contains(&mut self, tuple: &[Self::Term; 3]) -> Result<bool, Self::Error> {
        self.store.contains(tuple).await
    }
    async fn insert_inferred(
        &mut self,
        inference: Inference<Self::Term>,
    ) -> Result<bool, Self::Error> {
        self.store.insert_inferred(inference).await
    }
    async fn stage(&mut self, inference: Inference<Self::Term>) -> Result<u64, Self::Error> {
        self.store.stage(inference).await
    }
    async fn settle(&mut self) -> Result<u64, Self::Error> {
        self.store.settle().await
    }
    async fn malformed_list(
        &mut self,
        statement: [S::Term; 3],
        reason: MalformedList,
    ) -> Result<(), S::Error> {
        self.store.malformed_list(statement, reason).await
    }
    fn is_cancelled(&self) -> bool {
        self.store.is_cancelled() || self.access.is_cancelled()
    }
}
