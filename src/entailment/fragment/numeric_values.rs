//! The restricted fragment extended with selected numeric literal values.
use super::{
    Rdfs12FragmentEntailment, Rdfs12FragmentError, Rdfs12FragmentOutcome, Rdfs12FragmentRefutation,
    Rdfs12FragmentReport, Rdfs12FragmentRestriction,
    admission::{Admission, AdmissionInspection, SourceGrammar},
    evidence::{Inspection, is_reserved_iri},
};
use crate::{
    entailment::{
        EntailmentError, IriTermAccess, NumericValueError, NumericValueLimits, SimpleEntailment,
        numeric::{
            access::{Access, Graph},
            compare::Comparison,
            values::{self, LexicalBudget, Work},
        },
    },
    reasoning::{
        LiteralRole, LiteralRuleSelection, LiteralTermAccess, TermOccurrence, TermPosition,
        TripleSource,
    },
};

// Root-object literals of a selected datatype become exact values; others stay restricted.
struct SelectedValues {
    selected: LiteralRuleSelection,
    budget: LexicalBudget,
    work: Work,
}
impl<A> AdmissionInspection<A> for SelectedValues
where
    A: IriTermAccess + LiteralTermAccess,
{
    async fn inspect(
        &mut self,
        access: &A,
        occurrence: &TermOccurrence<A::Term>,
        inspection: Inspection,
    ) -> Result<Inspection, Rdfs12FragmentError<A::Term, A::Error>> {
        if inspection.restriction != Some(Rdfs12FragmentRestriction::Literal)
            || !occurrence.path.positions().eq([&TermPosition::Object])
        {
            // Quoted literals stay outside: triple-term refutation compares identities.
            return Ok(inspection);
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
        let inspected = values::inspect(
            &mut reader,
            self.selected,
            values::Recognition::Selected,
            &mut self.budget,
            &mut self.work,
        )
        .await;
        Rdfs12FragmentEntailment::cancelled(access)?;
        match inspected {
            Ok(Some(_)) => Ok(Inspection::non_iri(None)),
            // Opaque, mandatory-map and unselected literals have no value operation here.
            Ok(None) => Ok(inspection),
            // A complete strict mapping refused the form: no D-interpretation satisfies it.
            Err(NumericValueError::Lexical(_)) => Ok(Inspection::non_iri(Some(
                Rdfs12FragmentRestriction::IllTypedLiteral,
            ))),
            Err(error) => Err(Rdfs12FragmentError::NumericValue {
                occurrence: occurrence.clone(),
                error,
            }),
        }
    }
}

impl Rdfs12FragmentEntailment {
    /// Decide targets against the restricted source fragment extended with
    /// explicitly selected numeric literal values in root object positions.
    ///
    /// The datatype map is the mandatory RDF 1.2 map plus `selected`. Each admitted
    /// selected literal is read through EOF and strictly interpreted by
    /// `xsd-datatypes`; it denotes exactly that value in the countermodel. Values
    /// are XSD identities: float, double and decimal spaces are disjoint, signed
    /// zeros are distinct, NaN is one value per floating space and out-of-range
    /// floating forms round to infinities. Ordinary-projection matching compares
    /// these values with one consistent target blank assignment.
    ///
    /// Opaque, mandatory-map and unselected literals, and literals inside triple
    /// terms, stay outside the fragment. A refused selected lexical form is
    /// `Unsupported` with `IllTypedLiteral`: in the source it means no interpretation
    /// satisfies the source, so it is never a countermodel; in the target it is not
    /// evaluated further. No graph, closure or value index is built; one lexical
    /// buffer and at most two exact values are retained during matching.
    ///
    /// # Errors
    /// Storage, metadata/UTF-8, interpretation capacity, cancellation and exhausted
    /// work or byte budgets abort the attempt and never become a semantic verdict.
    pub async fn check_numeric<S, E, A>(
        &self,
        source: &S,
        target: &E,
        access: &A,
        selected: impl Into<LiteralRuleSelection>,
        values: NumericValueLimits,
    ) -> Result<Rdfs12FragmentOutcome<S::Term>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        E: TripleSource<Term = S::Term, Error = S::Error>,
        A: IriTermAccess<Term = S::Term, Error = S::Error> + LiteralTermAccess,
    {
        let selected = selected.into();
        let mut inspection = SelectedValues {
            selected,
            budget: LexicalBudget::new(values),
            work: Work::new(self.limits.search.steps.get()),
        };
        let source_occurrences = match self
            .admit_inspected(
                source,
                access,
                LiteralRole::Source,
                SourceGrammar::Restricted,
                &mut inspection,
            )
            .await?
        {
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
            .admit_inspected(
                target,
                access,
                LiteralRole::TargetContext,
                SourceGrammar::Restricted,
                &mut inspection,
            )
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
        // Admission and matching reads share one cumulative lexical-byte budget.
        let mut comparison =
            Comparison::new(access, selected, inspection.budget, self.limits.search);
        let iri_bytes = self.limits.iri_bytes;
        let select = |tuple: [S::Term; 3]| async move {
            let iri = access
                .iri(&tuple[1], iri_bytes)
                .await
                .map_err(|error| EntailmentError::Storage(NumericValueError::Storage(error)))?
                .ok_or(EntailmentError::TargetSelectionMetadata)?;
            if iri.as_ref().len() > iri_bytes.get() as usize {
                return Err(EntailmentError::TargetSelectionMetadata);
            }
            Ok(!is_reserved_iri(iri.as_ref()))
        };
        let matching = SimpleEntailment::new(self.limits.search)
            .check_selected_equivalent(
                &Graph(source),
                &Graph(target),
                &Access(access),
                select,
                report.search_steps,
                &mut comparison,
            )
            .await
            .map_err(Rdfs12FragmentError::NumericSearch)?;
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
}
