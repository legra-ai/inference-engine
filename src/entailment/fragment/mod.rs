//! Checked RDFS entailment and source consistency over explicit source grammars.
mod admission;
mod evidence;
mod numeric_values;
mod property;
mod schema;
mod schema_refutation;
mod schema_store;
mod schema_types;
mod triple_term;
mod types;
use super::{EntailmentError, EntailmentReport, IriTermAccess, SimpleEntailment};
use crate::reasoning::{LiteralRole, TripleSource};
use admission::Admission;
use evidence::{IriKind, TargetEvidence, is_reserved_iri};
pub use schema::Rdfs12SchemaEntailment;
pub use schema_types::{
    Rdfs12NumericConsistencyOutcome, Rdfs12SchemaConsistencyOutcome, Rdfs12SchemaConsistencyReport,
    Rdfs12SchemaOutcome, Rdfs12SchemaRefutation, Rdfs12SchemaRelation, Rdfs12SchemaReport,
    Rdfs12ValueReport,
};
pub use types::{
    Rdfs12FragmentError, Rdfs12FragmentLimits, Rdfs12FragmentOutcome, Rdfs12FragmentRefutation,
    Rdfs12FragmentReport, Rdfs12FragmentRestriction,
};

/// Decide targets against a checked, literal-free RDFS 1.2 source fragment.
///
/// Source roots may use ordinary predicates, declare an ordinary named property,
/// or assert `Resource subClassOf Class` / `Proposition subClassOf Property`.
/// Standard names in data components and quoted contents do not assert schema.
/// Both graphs must be normative RDF; scoped blanks/nested object terms are supported.
/// Free injective-constructor standard completions provide explicit countermodels:
/// failed ordinary projection, fixed-name datatype/property membership, or a target
/// triple term whose named predicate is unforced by the source. All candidate
/// scans and consistent matching share one cumulative work budget. A matching
/// projection with unresolved standard constraints remains inconclusive.
/// This does not enable the full `rdfs` execution selector.
pub struct Rdfs12FragmentEntailment {
    limits: Rdfs12FragmentLimits,
}
impl Rdfs12FragmentEntailment {
    /// Set every admission/cumulative-search budget explicitly.
    pub const fn new(limits: Rdfs12FragmentLimits) -> Self {
        Self { limits }
    }

    /// Admit the entire selected source and target before shared consistent matching.
    ///
    /// Reuse one immutable graph/dictionary domain through all scans. No facts,
    /// dictionary entries, closures or countermodel graphs are constructed here.
    /// Keep input snapshot/graph identity with the returned scoped result.
    ///
    /// # Errors
    /// Storage, cancellation and exhausted work/metadata budgets abort the check;
    /// even late failures invalidate any incomplete positive/negative result.
    pub async fn check<S, E, A>(
        &self,
        source: &S,
        target: &E,
        access: &A,
    ) -> Result<Rdfs12FragmentOutcome<S::Term>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        E: TripleSource<Term = S::Term, Error = S::Error>,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
    {
        let source_occurrences = match self.admit(source, access, LiteralRole::Source).await? {
            Admission::Accepted { count, .. } => count,
            Admission::Unsupported {
                restriction,
                occurrence,
            } => {
                return Ok(Rdfs12FragmentOutcome::Unsupported {
                    restriction,
                    occurrence,
                });
            }
        };
        let (target_occurrences, standard_constraint, evidence) = match self
            .admit(target, access, LiteralRole::TargetContext)
            .await?
        {
            Admission::Accepted {
                count,
                standard_constraint,
                datatype_typing,
                evidence,
            } => (count, standard_constraint.or(datatype_typing), evidence),
            Admission::Unsupported {
                restriction,
                occurrence,
            } => {
                return Ok(Rdfs12FragmentOutcome::Unsupported {
                    restriction,
                    occurrence,
                });
            }
        };
        Self::cancelled(access)?;
        let mut report = Rdfs12FragmentReport {
            source_occurrences,
            target_occurrences,
            projected_target_triples: 0,
            search_steps: 0,
        };
        if let Some(refutation) = self
            .refute_standard(source, target, access, evidence, &mut report)
            .await?
        {
            return Ok(Rdfs12FragmentOutcome::NotEntailed { report, refutation });
        }
        let matching = self
            .match_ordinary(source, target, access, report.search_steps)
            .await?;
        Self::cancelled(access)?;
        report.projected_target_triples = matching.target_triples;
        report.search_steps = matching.steps;
        Ok(if !matching.entailed {
            Rdfs12FragmentOutcome::NotEntailed {
                report,
                refutation: Rdfs12FragmentRefutation::OrdinaryProjection,
            }
        } else if let Some(occurrence) = standard_constraint {
            Rdfs12FragmentOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::UnresolvedStandardConstraint,
                occurrence,
            }
        } else {
            Rdfs12FragmentOutcome::Entailed(report)
        })
    }
    // Standard-vocabulary countermodel conditions shared by every admitted grammar.
    async fn refute_standard<S, E, A>(
        &self,
        source: &S,
        target: &E,
        access: &A,
        evidence: TargetEvidence<S::Term>,
        report: &mut Rdfs12FragmentReport,
    ) -> Result<Option<Rdfs12FragmentRefutation<S::Term>>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        E: TripleSource<Term = S::Term, Error = S::Error>,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
    {
        if let Some(refutation) = evidence.refutation {
            return Ok(Some(refutation));
        }
        if evidence.has_property_candidate {
            let (refutation, steps) = self
                .property_refutation(source, target, access, report.search_steps)
                .await?;
            report.search_steps = steps;
            if refutation.is_some() {
                return Ok(refutation);
            }
        }
        if evidence.has_triple_term_candidate {
            let (refutation, steps) = self
                .triple_term_refutation(source, target, access, report.search_steps)
                .await?;
            report.search_steps = steps;
            return Ok(refutation);
        }
        Ok(None)
    }
    async fn match_ordinary<S, E, A>(
        &self,
        source: &S,
        target: &E,
        access: &A,
        steps: u64,
    ) -> Result<EntailmentReport, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        E: TripleSource<Term = S::Term, Error = S::Error>,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
    {
        let select = |tuple: [S::Term; 3]| async move {
            Ok(self.selected_iri(access, &tuple[1]).await?.is_none())
        };
        SimpleEntailment::new(self.limits.search)
            .check_selected(source, target, access, Some(select), steps)
            .await
            .map_err(Rdfs12FragmentError::Search)
    }
    // The kind of a target predicate or class with a reserved name; `None` for an
    // ordinary name. The admitted term contract makes every predicate an IRI.
    async fn selected_iri<A: IriTermAccess>(
        &self,
        access: &A,
        term: &A::Term,
    ) -> Result<Option<IriKind>, EntailmentError<A::Error>> {
        let iri_bytes = self.limits.iri_bytes;
        let iri = access
            .iri(term, iri_bytes)
            .await
            .map_err(EntailmentError::Storage)?
            .ok_or(EntailmentError::TargetSelectionMetadata)?;
        let iri = iri.as_ref();
        if iri.len() > iri_bytes.get() as usize {
            return Err(EntailmentError::TargetSelectionMetadata);
        }
        Ok(is_reserved_iri(iri).then(|| IriKind::inspect(iri)))
    }
    fn cancelled<A: IriTermAccess>(
        access: &A,
    ) -> Result<(), Rdfs12FragmentError<A::Term, A::Error>> {
        if access.is_cancelled() {
            Err(Rdfs12FragmentError::Cancelled)
        } else {
            Ok(())
        }
    }
}
