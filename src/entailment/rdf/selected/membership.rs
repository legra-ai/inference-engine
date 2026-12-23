use super::inspection::SelectedReads;
use crate::{
    entailment::numeric::values::{Recognition, ValueError},
    reasoning::{
        Evidence, Inference, LiteralOccurrenceCursor, LiteralRole, LiteralTermAccess,
        LiteralTypingError, OccurrenceLimits, Rdf12LiteralOccurrences, Rdfs12SourceError,
        ReasoningError, ReasoningStore, Staging, TripleSource,
    },
};
use rdf_reasoning::{Rdf12Datatype, RdfMappedDatatype, RdfSelectedValue};
use std::num::NonZeroU64;

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

/// What to do with a source literal that has no known value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::entailment) enum Unvalued {
    /// Fail: the source inspection already found every literal well-typed.
    Refuse,
    /// Leave the literal untyped: the source inspection already reported it.
    Skip,
}

/// The datatype iff-condition over source literals: each recognized literal is
/// typed by every selected datatype, and by `xsd:string` or `rdf:langString`, whose
/// value space contains its value. A literal's own datatype is one of them.
pub(in crate::entailment) struct MembershipTyper<'a> {
    pub reads: &'a mut SelectedReads,
    pub traversal: OccurrenceLimits,
    pub occurrences: NonZeroU64,
    pub inferred: NonZeroU64,
    pub unvalued: Unvalued,
}
impl MembershipTyper<'_> {
    pub async fn run<S, G, A>(
        &mut self,
        store: &mut S,
        source: &G,
        access: &A,
    ) -> Result<u64, Rdfs12SourceError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        G: TripleSource<Term = S::Term, Error = S::Error>,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
    {
        let predicate = Self::resolve(store, RDF_TYPE).await?;
        let roots = source
            .scan([None, None, None])
            .await
            .map_err(ReasoningError::Storage)?;
        let mut cursor =
            Rdf12LiteralOccurrences::new(roots, access, LiteralRole::Source, self.traversal);
        let mut seen = 0_u64;
        let mut staging = Staging::new(self.inferred);
        while let Some((occurrence, mut reader)) = cursor
            .next()
            .await
            .map_err(|error| Rdfs12SourceError::Literals(LiteralTypingError::Cursor(error)))?
        {
            if seen == self.occurrences.get() {
                return Err(Rdfs12SourceError::Literals(
                    LiteralTypingError::OccurrenceLimit,
                ));
            }
            seen += 1;
            crate::cooperative::checkpoint(seen).await;
            if store.is_cancelled() {
                return Err(ReasoningError::Cancelled.into());
            }
            let before = self.reads.report.lexical_bytes;
            let value = match self.reads.value(&mut reader, Recognition::Comparable).await {
                Ok(Some(value)) => value,
                Ok(None) => continue,
                Err(error)
                    if self.unvalued == Unvalued::Skip
                        && (matches!(error, ValueError::Lexical(_))
                            || self.reads.refuses_one(&error)) =>
                {
                    continue;
                }
                // Source inspection already proved every selected literal well-typed.
                Err(ValueError::Lexical(_)) => {
                    return Err(Rdfs12SourceError::Literals(
                        LiteralTypingError::NumericValue {
                            occurrence,
                            error: ValueError::ReadContract,
                        },
                    ));
                }
                Err(error) => {
                    return Err(Rdfs12SourceError::Literals(
                        LiteralTypingError::NumericValue { occurrence, error },
                    ));
                }
            };
            let lexical_bytes = self.reads.report.lexical_bytes - before;
            for datatype in self.members(&value) {
                let class = Self::resolve(store, datatype.iri()).await?;
                let triple = [occurrence.literal.clone(), predicate.clone(), class];
                let inference = Inference {
                    triple,
                    evidence: Evidence::SelectedValue {
                        datatype,
                        occurrence: occurrence.clone(),
                        lexical_bytes,
                    },
                };
                staging.stage(store, inference).await?;
            }
        }
        staging.settle(store).await?;
        self.reads.report.inferred += staging.inferred();
        Ok(staging.inferred())
    }

    // bounded: at most the selectable catalogue plus one mandatory datatype.
    fn members(&self, value: &RdfSelectedValue) -> Vec<RdfMappedDatatype> {
        let mut members: Vec<_> = self
            .reads
            .map()
            .selected
            .rules()
            .map(RdfMappedDatatype::Selected)
            .filter(|datatype| value.is_member_of_mapped(*datatype))
            .collect();
        let mandatory = Rdf12Datatype::ALL.iter().copied();
        members.extend(
            mandatory
                .map(RdfMappedDatatype::Default)
                .filter(|datatype| value.is_member_of_mapped(*datatype)),
        );
        members
    }

    async fn resolve<S: ReasoningStore>(
        store: &mut S,
        iri: &str,
    ) -> Result<S::Term, Rdfs12SourceError<S::Term, S::Error>> {
        store
            .resolve_iri(iri)
            .await
            .map_err(|error| ReasoningError::Storage(error).into())
    }
}
