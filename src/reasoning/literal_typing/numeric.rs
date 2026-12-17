use super::{
    LiteralOccurrence, LiteralOccurrenceCursor, LiteralRole, LiteralTypingError,
    LiteralTypingLimits, LiteralTypingReport,
};
use crate::{
    entailment::{
        NumericConfigurationError, NumericValueLimits,
        numeric::values::{self, LexicalBudget, ValueError, Work},
    },
    reasoning::{
        Evidence, Inference, LexicalViolation, Limit, LiteralReader, Rdf12LiteralValidator,
        ReasoningError, ReasoningStore, SelectedLiteralRule,
        literal_selection::LiteralRuleSelection, plan::NumericLiteralClause,
    },
};
use rdf_reasoning::{RdfNumericLiteralRuleId, RdfXmlLiteralError, RdfXmlLiteralRuleId};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU64;
use xsd_datatypes::NumericLexicalError;

/// One completely inspected lexical violation, with its original semantic phase.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum NumericLiteralDiagnostic<T> {
    /// A mandatory default literal has no prescribed value.
    DefaultLexical {
        /// Exact key, root, position and semantic role.
        occurrence: LiteralOccurrence<T>,
        /// Complete lexical byte count.
        lexical_bytes: u64,
        /// Shared lexical violation observed through successful EOF.
        violation: LexicalViolation,
    },
    /// An explicitly selected numeric literal has no prescribed value.
    NumericLexical {
        /// Selected shared clause whose metadata premise could not be established.
        rule: RdfNumericLiteralRuleId,
        /// Exact key, root, position and semantic role.
        occurrence: LiteralOccurrence<T>,
        /// Complete lexical byte count.
        lexical_bytes: u64,
        /// Shared invalid grammar/range evidence; interpreter capacity failures are errors.
        error: NumericLexicalError,
    },
    /// An explicitly selected `rdf:XMLLiteral` is not valid self-contained XML content.
    XmlLiteralLexical {
        /// Selected shared clause whose metadata premise could not be established.
        rule: RdfXmlLiteralRuleId,
        /// Exact key, root, position and semantic role.
        occurrence: LiteralOccurrence<T>,
        /// Complete lexical byte count.
        lexical_bytes: u64,
        /// Always the shared lexical refusal; resource refusals are errors.
        error: RdfXmlLiteralError,
    },
}
/// Completed bounded numeric metadata phase, with at most one retained diagnostic.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NumericLiteralReport<T> {
    /// All examined literal appearances and bytes, and novel numeric typing tuples.
    pub typing: LiteralTypingReport,
    /// Numeric-service metadata, read and interpretation operations.
    /// Default/opaque streaming inspection has its own aggregate byte bound.
    pub value_steps: u64,
    /// Number of fully inspected lexical violations; zero is not a consistency proof.
    pub diagnostics: u64,
    /// First lexical violation, retained only after complete phase EOF.
    pub first_diagnostic: Option<NumericLiteralDiagnostic<T>>,
}
/// Execute selected shared integer/decimal/float/double/int and `rdf:XMLLiteral`
/// GrdfD1 metadata clauses.
///
/// Inspects every supplied payload, including mandatory and opaque literals.
/// It stages only validated selected numeric typing facts, with exact occurrence
/// provenance. A nonzero diagnostic count prevents publication of the attempt.
/// This operation does not assert or decide overall source consistency.
pub struct NumericLiteralTyper {
    selected: LiteralRuleSelection,
    limits: LiteralTypingLimits,
    maximum_literal: usize,
    maximum_work: NonZeroU64,
    role: LiteralRole,
}
impl NumericLiteralTyper {
    /// Select finite clauses, aggregate occurrence/output/byte bounds, per-numeric
    /// lexical storage, native work and one explicit source/target-context role.
    pub fn new(
        selected: impl Into<LiteralRuleSelection>,
        limits: LiteralTypingLimits,
        maximum_literal: usize,
        maximum_work: NonZeroU64,
        role: LiteralRole,
    ) -> Result<Self, NumericConfigurationError> {
        NumericValueLimits::new(maximum_literal, limits.bytes)?;
        Ok(Self {
            selected: selected.into(),
            limits,
            maximum_literal,
            maximum_work,
            role,
        })
    }
    /// Read the supplied immutable semantic occurrences through EOF and stage
    /// generalized typing facts using the common checked metadata-clause compiler.
    /// No graph, dictionary or value index is collected. One first diagnostic is
    /// retained while all later occurrences and payloads are inspected. Any later
    /// storage, invalid UTF-8/metadata, cancellation or budget error aborts the
    /// phase and invalidates staged facts and diagnostic observations.
    pub async fn run<S, C>(
        &self,
        store: &mut S,
        cursor: &mut C,
    ) -> Result<NumericLiteralReport<S::Term>, LiteralTypingError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        C: LiteralOccurrenceCursor<Term = S::Term, Error = S::Error>,
    {
        Self::cancel(store)?;
        // bounded: at most the shared numeric clauses and XMLLiteral, independent of graph size.
        let mut clauses = Vec::with_capacity(RdfNumericLiteralRuleId::ALL.len() + 1);
        for id in self.selected.rules() {
            clauses.push(
                NumericLiteralClause::compile(id, store)
                    .await
                    .map_err(LiteralTypingError::Reasoning)?,
            );
        }
        let mut report = NumericLiteralReport {
            typing: LiteralTypingReport::default(),
            value_steps: 0,
            diagnostics: 0,
            first_diagnostic: None,
        };
        let mut inspection = NumericInspection::new(
            self.selected,
            NumericValueLimits {
                maximum_literal: self.maximum_literal,
                maximum_total: self.limits.bytes,
            },
            self.maximum_work.get(),
        );
        loop {
            Self::cancel(store)?;
            let next = cursor.next().await.map_err(LiteralTypingError::Cursor)?;
            Self::cancel(store)?;
            let Some((occurrence, mut reader)) = next else {
                report.value_steps = inspection.work.used;
                return Ok(report);
            };
            if occurrence.role != self.role {
                return Err(LiteralTypingError::RoleMismatch {
                    expected: self.role,
                    occurrence,
                });
            }
            if report.typing.occurrences == self.limits.occurrences.get() {
                return Err(LiteralTypingError::OccurrenceLimit);
            }
            report.typing.occurrences += 1;
            crate::cooperative::checkpoint(report.typing.occurrences).await;
            Self::cancel(store)?;
            let inspected = inspection.inspect(&mut reader, &occurrence).await?;
            Self::cancel(store)?;
            let (valid, diagnostic, lexical_bytes, opaque) = inspected;
            report.typing.opaque += u64::from(opaque);
            report.typing.bytes = inspection.budget.bytes;
            if let Some(diagnostic) = diagnostic {
                report.diagnostics += 1;
                if report.first_diagnostic.is_none() {
                    report.first_diagnostic = Some(diagnostic);
                }
            }
            let Some(id) = valid else { continue };
            let clause = clauses
                .iter()
                .find(|clause| clause.id == id)
                .ok_or_else(|| {
                    LiteralTypingError::Reasoning(ReasoningError::UnsupportedNumericLiteralRule(id))
                })?;
            let triple = clause
                .metadata
                .ground(&occurrence.literal)
                .map_err(LiteralTypingError::Reasoning)?;
            if store
                .contains(&triple)
                .await
                .map_err(|e| LiteralTypingError::Reasoning(ReasoningError::Storage(e)))?
            {
                continue;
            }
            Self::cancel(store)?;
            if report.typing.inferred == self.limits.inferred.get() {
                return Err(LiteralTypingError::Reasoning(
                    ReasoningError::LimitExceeded(Limit::Inferred),
                ));
            }
            let inference = Inference {
                triple,
                evidence: Evidence::NumericLiteral {
                    rule: id,
                    occurrence,
                    lexical_bytes,
                },
            };
            if store
                .insert_inferred(inference)
                .await
                .map_err(|e| LiteralTypingError::Reasoning(ReasoningError::Storage(e)))?
            {
                report.typing.inferred += 1;
            }
        }
    }
    fn cancel<S: ReasoningStore>(store: &S) -> Result<(), LiteralTypingError<S::Term, S::Error>> {
        if store.is_cancelled() {
            Err(LiteralTypingError::Reasoning(ReasoningError::Cancelled))
        } else {
            Ok(())
        }
    }
}

// Shared complete lexical inspection for typing and source-model admission.
pub(crate) struct NumericInspection {
    selected: LiteralRuleSelection,
    pub budget: LexicalBudget,
    pub work: Work,
}
pub(crate) type InspectedNumeric<T> = (
    Option<SelectedLiteralRule>,
    Option<NumericLiteralDiagnostic<T>>,
    u64,
    bool,
);
impl NumericInspection {
    pub fn new(
        selected: LiteralRuleSelection,
        limits: NumericValueLimits,
        maximum_work: u64,
    ) -> Self {
        Self {
            selected,
            budget: LexicalBudget::new(limits),
            work: Work::new(maximum_work),
        }
    }
    pub async fn inspect<T: Clone, R: LiteralReader>(
        &mut self,
        reader: &mut R,
        occurrence: &LiteralOccurrence<T>,
    ) -> Result<InspectedNumeric<T>, LiteralTypingError<T, R::Error>> {
        let declared = {
            let metadata = reader.metadata();
            self.selected.find_rule(metadata.datatype().as_str())
        };
        let before = self.budget.bytes;
        let inspected =
            values::inspect(reader, self.selected, &mut self.budget, &mut self.work).await;
        if reader.is_cancelled() {
            return Err(LiteralTypingError::NumericValue {
                occurrence: occurrence.clone(),
                error: ValueError::Cancelled,
            });
        }
        let mut valid = None;
        let mut opaque = false;
        let diagnostic = match inspected {
            Ok(Some(_)) => {
                valid = declared;
                None
            }
            Ok(None) => {
                let inspected =
                    Rdf12LiteralValidator::new(self.budget.maximum_total - self.budget.bytes)
                        .inspect(reader)
                        .await
                        .map_err(|error| LiteralTypingError::Literal {
                            occurrence: occurrence.clone(),
                            error,
                        })?;
                if reader.is_cancelled() {
                    return Err(LiteralTypingError::NumericValue {
                        occurrence: occurrence.clone(),
                        error: ValueError::Cancelled,
                    });
                }
                self.budget.bytes += inspected.report.bytes;
                if inspected.report.datatype.is_none() {
                    opaque = true;
                }
                inspected
                    .violation
                    .map(|violation| NumericLiteralDiagnostic::DefaultLexical {
                        occurrence: occurrence.clone(),
                        lexical_bytes: inspected.report.bytes,
                        violation,
                    })
            }
            Err(ValueError::Lexical(error)) => {
                let Some(SelectedLiteralRule::Numeric(rule)) = declared else {
                    return Err(LiteralTypingError::NumericValue {
                        occurrence: occurrence.clone(),
                        error: ValueError::ReadContract,
                    });
                };
                Some(NumericLiteralDiagnostic::NumericLexical {
                    rule,
                    occurrence: occurrence.clone(),
                    lexical_bytes: self.budget.bytes - before,
                    error,
                })
            }
            Err(ValueError::XmlLexical(error)) => {
                let Some(SelectedLiteralRule::XmlLiteral(rule)) = declared else {
                    return Err(LiteralTypingError::NumericValue {
                        occurrence: occurrence.clone(),
                        error: ValueError::ReadContract,
                    });
                };
                Some(NumericLiteralDiagnostic::XmlLiteralLexical {
                    rule,
                    occurrence: occurrence.clone(),
                    lexical_bytes: self.budget.bytes - before,
                    error,
                })
            }
            Err(error) => {
                return Err(LiteralTypingError::NumericValue {
                    occurrence: occurrence.clone(),
                    error,
                });
            }
        };

        Ok((valid, diagnostic, self.budget.bytes - before, opaque))
    }
}
