use super::super::{
    Rdfs12FragmentEntailment, Rdfs12FragmentError, evidence::IriKind, property::root_occurrence,
};
use super::Rdfs12SchemaEntailment;
use crate::{
    entailment::{EntailmentError, IriTermAccess, matcher::State},
    reasoning::{
        LiteralRole, ReasoningStore, TermOccurrence, TermPosition, TripleCursor, TripleSource,
    },
};

impl IriKind {
    /// A class whose extension the datatype map fixes, never an ordinary class.
    pub(in super::super) const fn is_fixed_datatype_class(self) -> bool {
        matches!(
            self,
            Self::Datatype(_) | Self::Numeric(_) | Self::XmlLiteral | Self::LiteralClass
        )
    }
}

impl Rdfs12FragmentEntailment {
    /// Find a domain/range declaration into a fixed datatype class whose
    /// property has a nonempty extension in the completed closure.
    ///
    /// The ordinary-schema model gives an ordinary property exactly its asserted
    /// pairs propagated along subproperty paths, all present in the closure.
    /// Such a declaration therefore holds in the model exactly when that
    /// extension is empty; otherwise the model would need a value remapping.
    pub(in super::super) async fn datatype_extension<C, A, D>(
        &self,
        closure: &C,
        access: &A,
        work: &mut State,
        scratch: &mut D,
    ) -> Result<Option<TermOccurrence<C::Term>>, Rdfs12FragmentError<C::Term, C::Error>>
    where
        C: TripleSource,
        A: IriTermAccess<Term = C::Term, Error = C::Error>,
        D: ReasoningStore<Term = C::Term, Error = C::Error>,
    {
        for relation in [
            "http://www.w3.org/2000/01/rdf-schema#domain",
            "http://www.w3.org/2000/01/rdf-schema#range",
        ] {
            let predicate = scratch.resolve_iri(relation).await.map_err(|error| {
                Rdfs12FragmentError::Graph {
                    role: LiteralRole::Source,
                    error,
                }
            })?;
            let mut declarations = Self::open(closure, [None, Some(predicate), None]).await?;
            loop {
                Rdfs12SchemaEntailment::cancelled(scratch, access)?;
                work.step(access)
                    .await
                    .map_err(Rdfs12FragmentError::Search)?;
                let Some(root) = declarations.next().await.map_err(|error| {
                    Rdfs12FragmentError::Search(EntailmentError::Storage(error))
                })?
                else {
                    break;
                };
                let object = self
                    .root_iri(access, &root, TermPosition::Object, work)
                    .await?;
                if !object.is_some_and(IriKind::is_fixed_datatype_class) {
                    continue;
                }
                work.step(access)
                    .await
                    .map_err(Rdfs12FragmentError::Search)?;
                let mut extension =
                    Self::open(closure, [None, Some(root[0].clone()), None]).await?;
                let used = extension
                    .next()
                    .await
                    .map_err(|error| Rdfs12FragmentError::Search(EntailmentError::Storage(error)))?
                    .is_some();
                Rdfs12SchemaEntailment::cancelled(scratch, access)?;
                if used {
                    return Ok(Some(root_occurrence(&root, TermPosition::Object)));
                }
            }
        }
        Ok(None)
    }

    async fn open<C: TripleSource>(
        closure: &C,
        pattern: [Option<C::Term>; 3],
    ) -> Result<C::Cursor, Rdfs12FragmentError<C::Term, C::Error>> {
        closure
            .scan(pattern)
            .await
            .map_err(|error| Rdfs12FragmentError::Graph {
                role: LiteralRole::Source,
                error,
            })
    }
}
