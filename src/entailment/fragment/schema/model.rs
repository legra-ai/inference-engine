use super::{Attempt, Rdfs12SchemaEntailment};
use crate::{
    entailment::{
        EntailmentError, EntailmentReport, IriTermAccess, SimpleEntailment,
        fragment::{Rdfs12FragmentError, Rdfs12SchemaRefutation, evidence::IriKind},
        values::{Quotient, QuotientEquality, QuotientSource, QuotientTerms},
    },
    reasoning::{ReasoningStore, TripleSource},
};

/// One closed model of the source: its closure, seen through its equalities.
pub(super) struct SchemaModel<'a, S: TripleSource, C, E, A: IriTermAccess> {
    pub source: &'a S,
    /// The model's closure, already expressed in representatives.
    pub closure: &'a C,
    pub target: &'a E,
    pub access: &'a A,
    pub quotient: &'a Quotient<S::Term>,
}
impl<S, C, E, A> SchemaModel<'_, S, C, E, A>
where
    S: TripleSource,
    C: TripleSource<Term = S::Term, Error = S::Error>,
    E: TripleSource<Term = S::Term, Error = S::Error>,
    A: IriTermAccess<Term = S::Term, Error = S::Error>,
{
    /// Why this model falsifies the target; `None` when no checked condition does.
    pub async fn refute<D>(
        &self,
        checker: &Rdfs12SchemaEntailment,
        attempt: &mut Attempt<S::Term>,
        scratch: &mut D,
    ) -> Result<Option<Rdfs12SchemaRefutation<S::Term>>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        D: ReasoningStore<Term = S::Term, Error = S::Error>,
    {
        Rdfs12SchemaEntailment::cancelled(scratch, self.access)?;
        let ordinary = self.matching(checker, attempt, false).await?;
        attempt.record(ordinary);
        if !ordinary.entailed {
            return Ok(Some(Rdfs12SchemaRefutation::OrdinaryProjection));
        }
        if attempt.typings.is_present() {
            Rdfs12SchemaEntailment::cancelled(scratch, self.access)?;
            if attempt.typings.is_unsatisfiable() {
                return Ok(Some(Rdfs12SchemaRefutation::DatatypeProjection));
            }
            let typed = self.matching(checker, attempt, true).await?;
            attempt.record(typed);
            if !typed.entailed {
                return Ok(Some(Rdfs12SchemaRefutation::DatatypeProjection));
            }
        }
        Rdfs12SchemaEntailment::cancelled(scratch, self.access)?;
        if attempt.standard_constraint.is_none() {
            return Ok(None);
        }
        let terms = self.terms();
        checker
            .fragment
            .schema_refutation(
                &self.view(self.source),
                self.closure,
                &self.view(self.target),
                &terms,
                &mut attempt.work,
                scratch,
            )
            .await
    }

    async fn matching(
        &self,
        checker: &Rdfs12SchemaEntailment,
        attempt: &Attempt<S::Term>,
        with_typings: bool,
    ) -> Result<EntailmentReport, Rdfs12FragmentError<S::Term, S::Error>> {
        let terms = self.terms();
        let fragment = &checker.fragment;
        let typings = &attempt.typings;
        let access = &terms;
        let select = |[subject, predicate, class]: [S::Term; 3]| async move {
            match fragment.selected_iri(access, &predicate).await? {
                None => Ok(true),
                Some(IriKind::Type) if with_typings => {
                    // Only a named class can be a datatype class.
                    let class = access
                        .iri(&class, fragment.limits.iri_bytes)
                        .await
                        .map_err(EntailmentError::Storage)?
                        .map(|iri| IriKind::inspect(iri.as_ref()));
                    Ok(typings.is_matched(&subject, class))
                }
                Some(_) => Ok(false),
            }
        };
        SimpleEntailment::new(fragment.limits.search)
            .check_selected_equivalent(
                self.closure,
                &self.view(self.target),
                access,
                select,
                attempt.work.steps,
                &mut QuotientEquality(access),
            )
            .await
            .map_err(Rdfs12FragmentError::Search)
    }

    fn terms(&self) -> QuotientTerms<'_, A> {
        QuotientTerms {
            access: self.access,
            quotient: self.quotient,
        }
    }

    fn view<'s, G: TripleSource<Term = S::Term>>(&'s self, source: &'s G) -> QuotientSource<'s, G> {
        QuotientSource {
            source,
            quotient: self.quotient,
        }
    }
}
