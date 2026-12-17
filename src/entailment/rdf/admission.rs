use super::{Rdf12EntailmentError, Rdf12Restriction};
use crate::{
    entailment::IriTermAccess,
    reasoning::{
        LiteralRole, OccurrenceLimits, Rdf12AxiomSeeder, Rdf12ContainerAccess,
        Rdf12OccurrenceCursor, Rdfs12SourceError, ReasoningError, ReasoningStore, TermOccurrence,
        TermPosition, TripleSource,
    },
};
use std::num::NonZeroU32;

/// One graph's admission result: appearance count or the first restriction.
pub(super) enum Admitted<T> {
    Accepted(u64),
    Unsupported {
        restriction: Rdf12Restriction,
        occurrence: TermOccurrence<T>,
    },
}

/// Admit one immutable RDF graph and seed the RDF axiom of each container IRI.
///
/// Rejects triple terms and generalized root positions. Every appearing
/// canonical `rdf:_n` receives exactly its RDF axiom, never RDFS axioms.
pub(super) struct Rdf12Admission {
    pub(super) traversal: OccurrenceLimits,
    pub(super) iri_bytes: NonZeroU32,
}
impl Rdf12Admission {
    pub(super) async fn run<G, S, A>(
        &self,
        graph: &G,
        role: LiteralRole,
        store: &mut S,
        access: &A,
        seeds: &mut Rdf12AxiomSeeder,
    ) -> Result<Admitted<G::Term>, Rdf12EntailmentError<G::Term, G::Error>>
    where
        G: TripleSource,
        S: ReasoningStore<Term = G::Term, Error = G::Error>,
        A: IriTermAccess<Term = G::Term, Error = G::Error>
            + Rdf12ContainerAccess<Term = G::Term, Error = G::Error>,
    {
        let roots = graph
            .scan([None, None, None])
            .await
            .map_err(|error| Rdfs12SourceError::from(ReasoningError::Storage(error)))?;
        let mut cursor = Rdf12OccurrenceCursor::new(roots, access, role, self.traversal);
        let mut count = 0_u64;
        while let Some(occurrence) = cursor.next().await.map_err(Rdfs12SourceError::Traversal)? {
            count = count
                .checked_add(1)
                .ok_or(Rdf12EntailmentError::CounterOverflow)?;
            if cursor.current_is_triple_term() {
                return Ok(Admitted::Unsupported {
                    restriction: Rdf12Restriction::TripleTerm,
                    occurrence,
                });
            }
            if self.generalized(access, &occurrence).await? {
                return Ok(Admitted::Unsupported {
                    restriction: Rdf12Restriction::GeneralizedPosition,
                    occurrence,
                });
            }
            self.seed_container(store, access, seeds, &occurrence)
                .await?;
        }
        Ok(Admitted::Accepted(count))
    }

    // Root subjects must be IRIs or blanks; root predicates must be IRIs.
    async fn generalized<A: IriTermAccess>(
        &self,
        access: &A,
        occurrence: &TermOccurrence<A::Term>,
    ) -> Result<bool, Rdf12EntailmentError<A::Term, A::Error>> {
        let mut path = occurrence.path.positions();
        let position = *path.next().expect("nonempty occurrence path");
        if path.next().is_some() || position == TermPosition::Object {
            return Ok(false);
        }
        let metadata = |error| Rdf12EntailmentError::Metadata {
            occurrence: occurrence.clone(),
            error,
        };
        if access
            .iri(&occurrence.term, self.iri_bytes)
            .await
            .map_err(metadata)?
            .is_some()
        {
            return Ok(false);
        }
        if position == TermPosition::Predicate {
            return Ok(true);
        }
        Ok(!access.is_blank(&occurrence.term).await.map_err(metadata)?)
    }

    async fn seed_container<S, A>(
        &self,
        store: &mut S,
        access: &A,
        seeds: &mut Rdf12AxiomSeeder,
        occurrence: &TermOccurrence<S::Term>,
    ) -> Result<(), Rdf12EntailmentError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        A: Rdf12ContainerAccess<Term = S::Term, Error = S::Error>,
    {
        let descriptor = access
            .container_property(&occurrence.term, self.iri_bytes)
            .await
            .map_err(|error| Rdfs12SourceError::Vocabulary {
                occurrence: occurrence.clone(),
                error,
            })?;
        let Some(descriptor) = descriptor else {
            return Ok(());
        };
        if descriptor.iri().len() > self.iri_bytes.get() as usize {
            return Err(Rdfs12SourceError::VocabularyLimit.into());
        }
        let resolved = store
            .resolve_iri(descriptor.iri())
            .await
            .map_err(|error| Rdfs12SourceError::from(ReasoningError::Storage(error)))?;
        if resolved != occurrence.term {
            return Err(Rdfs12SourceError::VocabularyIdentity.into());
        }
        seeds
            .seed_rdf_container(store, &descriptor)
            .await
            .map_err(Rdfs12SourceError::from)?;
        Ok(())
    }
}
