use super::{Rdf12ContainerAccess, Rdfs12SourceError};
use crate::reasoning::{
    LiteralRole, OccurrenceLimits, Rdf12AxiomSeeder, Rdf12OccurrenceCursor, ReasoningError,
    ReasoningStore, Roots, TripleSource,
};
use std::num::NonZeroU32;

/// Seeds the axioms of every container property IRI appearing in the store,
/// triple terms included.
pub(crate) struct ContainerVocabulary {
    pub traversal: OccurrenceLimits,
    pub iri_bytes: NonZeroU32,
}
impl ContainerVocabulary {
    pub(crate) async fn run<S, A>(
        &self,
        store: &mut S,
        access: &A,
        seeds: &mut Rdf12AxiomSeeder,
    ) -> Result<(), Rdfs12SourceError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        A: Rdf12ContainerAccess<Term = S::Term, Error = S::Error>,
    {
        let view = store.snapshot().await.map_err(ReasoningError::Storage)?;
        self.of(store, &view, access, seeds).await
    }
    /// The same for the terms of another source.
    pub(crate) async fn of<S, G, A>(
        &self,
        store: &mut S,
        source: &G,
        access: &A,
        seeds: &mut Rdf12AxiomSeeder,
    ) -> Result<(), Rdfs12SourceError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        G: TripleSource<Term = S::Term, Error = S::Error>,
        A: Rdf12ContainerAccess<Term = S::Term, Error = S::Error>,
    {
        let roots = Roots::ContainerProperties.of(source).await?;
        let mut cursor =
            Rdf12OccurrenceCursor::new(roots, access, LiteralRole::Source, self.traversal);
        while let Some(occurrence) = cursor.next().await.map_err(Rdfs12SourceError::Traversal)? {
            let descriptor = access
                .container_property(&occurrence.term, self.iri_bytes)
                .await
                .map_err(|error| Rdfs12SourceError::Vocabulary {
                    occurrence: occurrence.clone(),
                    error,
                })?;
            let Some(descriptor) = descriptor else {
                continue;
            };
            if descriptor.iri().len() > self.iri_bytes.get() as usize {
                return Err(Rdfs12SourceError::VocabularyLimit);
            }
            let resolved = store
                .resolve_iri(descriptor.iri())
                .await
                .map_err(ReasoningError::Storage)?;
            if resolved != occurrence.term {
                return Err(Rdfs12SourceError::VocabularyIdentity);
            }
            seeds.seed_container(store, &descriptor).await?;
        }
        Ok(())
    }
}
