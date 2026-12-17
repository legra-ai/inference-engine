use super::{
    Rdfs12FragmentEntailment, Rdfs12FragmentError, Rdfs12SchemaEntailment, Rdfs12SchemaRefutation,
    Rdfs12SchemaRelation, evidence::IriKind, property::root_occurrence,
};
use crate::{
    entailment::{EntailmentError, IriTermAccess, matcher::State},
    reasoning::{LiteralRole, ReasoningStore, TermPosition, TripleCursor, TripleSource},
};

impl Rdfs12FragmentEntailment {
    pub(super) async fn schema_refutation<S, C, E, A, D>(
        &self,
        source: &S,
        closure: &C,
        target: &E,
        access: &A,
        work: &mut State,
        scratch: &mut D,
    ) -> Result<Option<Rdfs12SchemaRefutation<S::Term>>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        C: TripleSource<Term = S::Term, Error = S::Error>,
        E: TripleSource<Term = S::Term, Error = S::Error>,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
        D: ReasoningStore<Term = S::Term, Error = S::Error>,
    {
        Rdfs12SchemaEntailment::cancelled(scratch, access)?;
        work.step(access)
            .await
            .map_err(Rdfs12FragmentError::Search)?;
        let mut rows =
            target
                .scan([None, None, None])
                .await
                .map_err(|error| Rdfs12FragmentError::Graph {
                    role: LiteralRole::TargetContext,
                    error,
                })?;
        // bounded: one current candidate/probe cursor and the first refutation.
        let mut refutation = None;
        loop {
            Rdfs12SchemaEntailment::cancelled(scratch, access)?;
            work.step(access)
                .await
                .map_err(Rdfs12FragmentError::Search)?;
            let row = rows
                .next()
                .await
                .map_err(|error| Rdfs12FragmentError::Search(EntailmentError::Storage(error)))?;
            Rdfs12SchemaEntailment::cancelled(scratch, access)?;
            let Some(root) = row else { break };
            // Invalidate pending evidence on late EOF errors; issue no more probes.
            if refutation.is_some() {
                continue;
            }
            let predicate = self
                .root_iri(access, &root, TermPosition::Predicate, work)
                .await?
                .ok_or(Rdfs12FragmentError::Search(
                    EntailmentError::TargetSelectionMetadata,
                ))?;
            Rdfs12SchemaEntailment::cancelled(scratch, access)?;
            if predicate == IriKind::ContainerProperty {
                refutation = Some(Rdfs12SchemaRefutation::EmptyContainerProperty {
                    occurrence: root_occurrence(&root, TermPosition::Predicate),
                });
                continue;
            }
            if !matches!(
                predicate,
                IriKind::Domain | IriKind::Range | IriKind::SubClass | IriKind::SubProperty
            ) {
                continue;
            }
            let subject = self
                .root_iri(access, &root, TermPosition::Subject, work)
                .await?;
            Rdfs12SchemaEntailment::cancelled(scratch, access)?;
            if subject != Some(IriKind::Ordinary) {
                continue;
            }
            let object = self
                .root_iri(access, &root, TermPosition::Object, work)
                .await?;
            Rdfs12SchemaEntailment::cancelled(scratch, access)?;
            if object != Some(IriKind::Ordinary) {
                continue;
            }
            let path = matches!(predicate, IriKind::SubClass | IriKind::SubProperty);
            let absent = if path {
                // Diagonal pairs are outside the certificate: the model makes every
                // resource a class and may need a reflexive property pair.
                if root[0] == root[2] {
                    continue;
                }
                !Self::contains_schema_pair(closure, &root, access, work, scratch).await?
            } else {
                !Self::contains_schema_pair(source, &root, access, work, scratch).await?
            };
            if absent {
                let occurrence = root_occurrence(&root, TermPosition::Predicate);
                refutation = Some(if predicate == IriKind::SubClass {
                    Rdfs12SchemaRefutation::AbsentSubclassPath { occurrence }
                } else if predicate == IriKind::SubProperty {
                    Rdfs12SchemaRefutation::AbsentSubpropertyPath { occurrence }
                } else {
                    Rdfs12SchemaRefutation::AbsentDeclaration {
                        relation: if predicate == IriKind::Domain {
                            Rdfs12SchemaRelation::Domain
                        } else {
                            Rdfs12SchemaRelation::Range
                        },
                        occurrence,
                    }
                });
            }
        }
        Rdfs12SchemaEntailment::cancelled(scratch, access)?;
        Ok(refutation)
    }

    async fn contains_schema_pair<S, A, D>(
        source: &S,
        root: &[S::Term; 3],
        access: &A,
        work: &mut State,
        scratch: &mut D,
    ) -> Result<bool, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
        D: ReasoningStore<Term = S::Term, Error = S::Error>,
    {
        Rdfs12SchemaEntailment::cancelled(scratch, access)?;
        work.step(access)
            .await
            .map_err(Rdfs12FragmentError::Search)?;
        let mut probe = source.scan(root.clone().map(Some)).await.map_err(|error| {
            Rdfs12FragmentError::Graph {
                role: LiteralRole::Source,
                error,
            }
        })?;
        let mut found = false;
        loop {
            Rdfs12SchemaEntailment::cancelled(scratch, access)?;
            work.step(access)
                .await
                .map_err(Rdfs12FragmentError::Search)?;
            let row = probe
                .next()
                .await
                .map_err(|error| Rdfs12FragmentError::Search(EntailmentError::Storage(error)))?;
            Rdfs12SchemaEntailment::cancelled(scratch, access)?;
            let Some(row) = row else { break };
            if row != *root {
                return Err(Rdfs12FragmentError::SchemaProbe {
                    expected: root.clone(),
                    observed: row,
                });
            }
            found = true;
        }
        Rdfs12SchemaEntailment::cancelled(scratch, access)?;
        Ok(found)
    }
}
