use super::Rdf12SelectedMap;
use crate::{
    entailment::{IriTermAccess, rdf::Rdf12Restriction},
    reasoning::{
        LiteralRole, OccurrencePath, Rdfs12SourceError, ReasoningError, ReasoningStore,
        TermOccurrence, TermPosition, TripleCursor, TripleSource,
    },
};

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

/// Value-space shapes the canonical model with fresh values cannot represent.
///
/// A source resource typed by a selected datatype may be forced to equal a named
/// value (finite or overlapping value spaces) and is a member of every superset
/// datatype; a target blank typed by a selected datatype may need a value in an
/// intersection of overlapping spaces. Both are reported as unsupported.
pub(in crate::entailment::rdf) struct SelectedRestrictions {
    pub map: Rdf12SelectedMap,
}
impl SelectedRestrictions {
    /// The first source triple typing a resource by a selected datatype.
    pub async fn source<S, G>(
        &self,
        store: &mut S,
        source: &G,
    ) -> Result<
        Option<(Rdf12Restriction, TermOccurrence<S::Term>)>,
        Rdfs12SourceError<S::Term, S::Error>,
    >
    where
        S: ReasoningStore,
        G: TripleSource<Term = S::Term, Error = S::Error>,
    {
        self.first(store, source, LiteralRole::Source, |_| async { Ok(true) })
            .await
            .map(|found| found.map(|o| (Rdf12Restriction::SelectedDatatypeMember, o)))
    }

    /// The first target triple typing a blank node by a selected datatype.
    pub async fn target<S, G, A>(
        &self,
        store: &mut S,
        target: &G,
        access: &A,
    ) -> Result<
        Option<(Rdf12Restriction, TermOccurrence<S::Term>)>,
        Rdfs12SourceError<S::Term, S::Error>,
    >
    where
        S: ReasoningStore,
        G: TripleSource<Term = S::Term, Error = S::Error>,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
    {
        self.first(
            store,
            target,
            LiteralRole::TargetContext,
            |subject| async move {
                access
                    .is_blank(&subject)
                    .await
                    .map_err(|error| ReasoningError::Storage(error).into())
            },
        )
        .await
        .map(|found| found.map(|o| (Rdf12Restriction::SelectedDatatypeVariable, o)))
    }

    async fn first<S, G, F, Fut>(
        &self,
        store: &mut S,
        graph: &G,
        role: LiteralRole,
        mut matches: F,
    ) -> Result<Option<TermOccurrence<S::Term>>, Rdfs12SourceError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        G: TripleSource<Term = S::Term, Error = S::Error>,
        F: FnMut(S::Term) -> Fut,
        Fut: Future<Output = Result<bool, Rdfs12SourceError<S::Term, S::Error>>>,
    {
        let predicate = store
            .resolve_iri(RDF_TYPE)
            .await
            .map_err(ReasoningError::Storage)?;
        for datatype in self.map.selected.rules() {
            let class = store
                .resolve_iri(datatype.iri())
                .await
                .map_err(ReasoningError::Storage)?;
            let mut rows = graph
                .scan([None, Some(predicate.clone()), Some(class)])
                .await
                .map_err(ReasoningError::Storage)?;
            while let Some(row) = rows.next().await.map_err(ReasoningError::Storage)? {
                if store.is_cancelled() {
                    return Err(ReasoningError::Cancelled.into());
                }
                if matches(row[0].clone()).await? {
                    return Ok(Some(TermOccurrence {
                        term: row[0].clone(),
                        root: row.clone(),
                        parent: row,
                        role,
                        path: OccurrencePath::root(TermPosition::Subject),
                    }));
                }
            }
        }
        Ok(None)
    }
}
