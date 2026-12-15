use super::super::{
    Rdfs12FragmentEntailment, Rdfs12FragmentError, Rdfs12FragmentRestriction,
    Rdfs12SchemaConsistencyOutcome, Rdfs12SchemaConsistencyReport,
    admission::{Admission, AdmissionInspection, SourceGrammar},
    evidence::Inspection,
};
use super::Rdfs12SchemaEntailment;
use crate::{
    entailment::IriTermAccess,
    reasoning::{
        LiteralOccurrence, LiteralRole, LiteralTermAccess, Rdf12LiteralValidator,
        Rdf12SourceDiagnostic, TermOccurrence, TermPosition, TripleSource,
    },
};

struct LiteralModel<T> {
    maximum_bytes: u64,
    report: Rdfs12SchemaConsistencyReport,
    diagnostic: Option<Rdf12SourceDiagnostic<T>>,
}
impl<A> AdmissionInspection<A> for LiteralModel<A::Term>
where
    A: IriTermAccess + LiteralTermAccess,
{
    async fn inspect(
        &mut self,
        access: &A,
        occurrence: &TermOccurrence<A::Term>,
        inspection: Inspection,
    ) -> Result<Inspection, Rdfs12FragmentError<A::Term, A::Error>> {
        if inspection.restriction != Some(Rdfs12FragmentRestriction::Literal) {
            return Ok(inspection);
        }
        if occurrence.path.positions().last() != Some(&TermPosition::Object) {
            return Ok(Inspection::non_iri(Some(
                Rdfs12FragmentRestriction::GeneralizedPosition,
            )));
        }
        let mut reader = access
            .open_literal(&occurrence.term)
            .await
            .map_err(|error| Rdfs12FragmentError::Metadata {
                occurrence: occurrence.clone(),
                error,
            })?
            .ok_or_else(|| Rdfs12FragmentError::MissingLiteral {
                occurrence: occurrence.clone(),
            })?;
        Rdfs12FragmentEntailment::cancelled(access)?;
        let literal = LiteralOccurrence {
            literal: occurrence.term.clone(),
            root: occurrence.root.clone(),
            role: occurrence.role,
            path: occurrence.path.clone(),
        };
        let inspected = Rdf12LiteralValidator::new(self.maximum_bytes - self.report.lexical_bytes)
            .inspect(&mut reader)
            .await
            .map_err(|error| Rdfs12FragmentError::Literal {
                occurrence: literal.clone(),
                error,
            })?;
        Rdfs12FragmentEntailment::cancelled(access)?;
        self.report.literal_occurrences = self
            .report
            .literal_occurrences
            .checked_add(1)
            .ok_or(Rdfs12FragmentError::CounterOverflow)?;
        self.report.lexical_bytes = self
            .report
            .lexical_bytes
            .checked_add(inspected.report.bytes)
            .ok_or(Rdfs12FragmentError::CounterOverflow)?;
        // Bounded: retain one diagnostic; later literals and final graph EOF still run.
        if self.diagnostic.is_none()
            && let Some(violation) = inspected.violation
        {
            self.diagnostic = Some(Rdf12SourceDiagnostic::IllTypedLiteral {
                occurrence: literal,
                lexical_bytes: inspected.report.bytes,
                violation,
            });
        }
        Ok(Inspection::non_iri(None))
    }
}

impl Rdfs12SchemaEntailment {
    /// Decide consistency within the ordinary-schema model and mandatory default map.
    ///
    /// Fully admit the selected immutable source, including nested object literals.
    /// Stream every literal through the shared metadata/UTF-8/default-datatype
    /// validator using one aggregate `maximum_literal_bytes` budget. Zero permits
    /// only empty lexical forms, each checked through EOF. Occurrence, nesting and
    /// IRI budgets also apply; matching and structural fixpoint limits are unused.
    ///
    /// Valid recognized literals have their prescribed values. Unrecognized
    /// datatypes have unconstrained literal denotations in the source model;
    /// their lexical forms are not checked against an unrequested datatype map.
    /// A fully inspected ill-typed default literal proves inconsistency. Both
    /// outcomes require complete source EOF and final cancellation checks.
    ///
    /// Retained state is bounded by traversal depth, the validator's fixed buffer
    /// and one diagnostic. No target, closure, graph copy or dictionary is built.
    /// Keep the selected graph/snapshot, term-domain and implementation identities
    /// with the report. Serialized observations are not independent proof checks.
    /// Literal-bearing entailment and negative-decision guards are separate.
    ///
    /// # Errors
    /// Storage, missing literal access, invalid metadata/UTF-8, cancellation and
    /// exhausted budgets abort the attempt, including after a pending diagnostic.
    /// Unsupported source syntax/schema gives no consistency verdict. Additional
    /// recognized datatypes and modified default maps require another procedure.
    pub async fn check_consistency<S, A>(
        &self,
        source: &S,
        access: &A,
        maximum_literal_bytes: u64,
    ) -> Result<Rdfs12SchemaConsistencyOutcome<S::Term>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        A: IriTermAccess<Term = S::Term, Error = S::Error> + LiteralTermAccess,
    {
        let mut literals = LiteralModel {
            maximum_bytes: maximum_literal_bytes,
            report: Rdfs12SchemaConsistencyReport {
                source_occurrences: 0,
                literal_occurrences: 0,
                lexical_bytes: 0,
            },
            diagnostic: None,
        };
        let admitted = self
            .fragment
            .admit_inspected(
                source,
                access,
                LiteralRole::Source,
                SourceGrammar::OrdinarySchema,
                &mut literals,
            )
            .await?;
        Rdfs12FragmentEntailment::cancelled(access)?;
        Ok(match admitted {
            Admission::Accepted { count, .. } => {
                literals.report.source_occurrences = count;
                match literals.diagnostic {
                    Some(diagnostic) => Rdfs12SchemaConsistencyOutcome::Inconsistent {
                        report: literals.report,
                        diagnostic,
                    },
                    None => Rdfs12SchemaConsistencyOutcome::Consistent(literals.report),
                }
            }
            Admission::Unsupported {
                restriction,
                occurrence,
            } => Rdfs12SchemaConsistencyOutcome::Unsupported {
                restriction,
                occurrence,
            },
        })
    }
}
