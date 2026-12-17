use super::super::{
    Rdfs12FragmentEntailment, Rdfs12FragmentError, Rdfs12FragmentRestriction,
    Rdfs12NumericConsistencyOutcome, Rdfs12SchemaConsistencyReport,
    admission::{Admission, AdmissionInspection, SourceGrammar},
    evidence::Inspection,
};
use super::Rdfs12SchemaEntailment;
use crate::{
    entailment::{IriTermAccess, NumericValueLimits},
    reasoning::{
        LiteralOccurrence, LiteralRole, LiteralRuleSelection, LiteralTermAccess, NumericInspection,
        NumericLiteralDiagnostic, TermOccurrence, TermPosition, TripleSource,
    },
};
struct NumericModel<T> {
    inspection: NumericInspection,
    literal_occurrences: u64,
    diagnostic: Option<NumericLiteralDiagnostic<T>>,
}
impl<A> AdmissionInspection<A> for NumericModel<A::Term>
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
        let (_, diagnostic, _, _) = self
            .inspection
            .inspect(&mut reader, &literal)
            .await
            .map_err(Rdfs12FragmentError::NumericLiteral)?;
        Rdfs12FragmentEntailment::cancelled(access)?;
        self.literal_occurrences = self
            .literal_occurrences
            .checked_add(1)
            .ok_or(Rdfs12FragmentError::CounterOverflow)?;
        if self.diagnostic.is_none() {
            self.diagnostic = diagnostic;
        }
        Ok(Inspection::non_iri(None))
    }
}
impl Rdfs12SchemaEntailment {
    /// Certify source consistency in the ordinary-schema model with explicitly
    /// selected integer/decimal/float/double/int and XMLLiteral meanings in
    /// addition to the mandatory default map.
    ///
    /// This adds only selected self-subclass, datatype/Literal declarations and
    /// asserted integer-subclass-decimal, int-subclass-integer and
    /// int-subclass-decimal edges to the existing source grammar.
    /// The reverse edge, numeric range constraints and arbitrary fixed-class schema
    /// remain unsupported. Value-space inclusion never invents an RDF schema edge.
    /// Opaque literals receive unconstrained denotations; selected valid literals
    /// receive their exact prescribed values. Every payload and the source cursor
    /// must reach EOF before a verdict. No graph, value index or closure is built.
    ///
    /// One bounded lexical buffer, recursive traversal state and one diagnostic are
    /// retained. Native work uses the fragment's search-step budget; lexical reads
    /// use one cumulative value byte budget. Snapshot/map identities are caller-owned.
    /// This model theorem does not broaden any entailment or negative-decision guard.
    ///
    /// # Errors
    /// Storage, metadata/UTF-8, interpretation capacity, cancellation and exhausted
    /// budgets invalidate the attempt, including any pending lexical diagnostic.
    pub async fn check_numeric_consistency<S, A>(
        &self,
        source: &S,
        access: &A,
        selected: impl Into<LiteralRuleSelection>,
        values: NumericValueLimits,
    ) -> Result<Rdfs12NumericConsistencyOutcome<S::Term>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        A: IriTermAccess<Term = S::Term, Error = S::Error> + LiteralTermAccess,
    {
        let selection = selected.into();
        let mut model = NumericModel {
            inspection: NumericInspection::new(
                selection,
                values,
                self.fragment.limits.search.steps.get(),
            ),
            literal_occurrences: 0,
            diagnostic: None,
        };
        let admitted = self
            .fragment
            .admit_inspected(
                source,
                access,
                LiteralRole::Source,
                SourceGrammar::NumericSchema(selection),
                &mut model,
            )
            .await?;
        Rdfs12FragmentEntailment::cancelled(access)?;
        Ok(match admitted {
            Admission::Accepted { count, .. } => {
                let report = Rdfs12SchemaConsistencyReport {
                    source_occurrences: count,
                    literal_occurrences: model.literal_occurrences,
                    lexical_bytes: model.inspection.budget.bytes,
                };
                let value_steps = model.inspection.work.used;
                match model.diagnostic {
                    Some(diagnostic) => Rdfs12NumericConsistencyOutcome::Inconsistent {
                        report,
                        value_steps,
                        diagnostic,
                    },
                    None => Rdfs12NumericConsistencyOutcome::Consistent {
                        report,
                        value_steps,
                    },
                }
            }
            Admission::Unsupported {
                restriction,
                occurrence,
            } => Rdfs12NumericConsistencyOutcome::Unsupported {
                restriction,
                occurrence,
            },
        })
    }
}
