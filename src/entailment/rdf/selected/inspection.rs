use super::{Rdf12SelectedMap, Rdf12SelectedReport};
use crate::{
    entailment::numeric::values::{self, LexicalBudget, Recognition, ValueError, Work},
    reasoning::{
        LiteralOccurrence, LiteralOccurrenceCursor, LiteralReader, LiteralRole, LiteralTermAccess,
        LiteralTypingError, OccurrenceLimits, Rdf12LiteralOccurrences, Rdf12SourceDiagnostic,
        Rdf12SourceDiagnosticSink, Rdfs12SourceError, ReasoningError, SourceLiteralLimits,
        TripleSource,
    },
};
use rdf_reasoning::{RdfSelectedDatatype, RdfSelectedValue, RdfSelectedValueError};
use std::num::NonZeroU64;

/// One selected literal whose lexical form has no value.
pub(in crate::entailment) struct SelectedViolation<T> {
    pub rule: RdfSelectedDatatype,
    pub occurrence: LiteralOccurrence<T>,
    pub lexical_bytes: u64,
    pub error: RdfSelectedValueError,
}

/// Receives each selected lexical violation of one inspected graph.
pub(in crate::entailment) trait ViolationSink<T, E>: Send {
    fn record(
        &mut self,
        violation: SelectedViolation<T>,
    ) -> impl Future<Output = Result<(), Rdfs12SourceError<T, E>>> + Send;
    /// The interpreter refused one literal because of a bound of that literal
    /// alone. By default this ends the inspection.
    fn refused(
        &mut self,
        _rule: RdfSelectedDatatype,
        occurrence: LiteralOccurrence<T>,
        error: ValueError<E>,
    ) -> impl Future<Output = Result<(), Rdfs12SourceError<T, E>>> + Send
    where
        T: Send,
        E: Send,
    {
        std::future::ready(Err(Rdfs12SourceError::Literals(
            LiteralTypingError::NumericValue { occurrence, error },
        )))
    }
}

/// Attempt-wide selected value reads: one lexical budget and one work budget.
pub(in crate::entailment) struct SelectedReads {
    map: Rdf12SelectedMap,
    budget: LexicalBudget,
    work: Work,
    /// Bytes charged before the last literal that was read.
    start: u64,
    pub report: Rdf12SelectedReport,
}
impl SelectedReads {
    pub fn new(map: Rdf12SelectedMap) -> Self {
        Self {
            map,
            budget: LexicalBudget::new(map.values),
            work: Work::new(map.work.get()),
            start: 0,
            report: Rdf12SelectedReport::default(),
        }
    }

    pub fn map(&self) -> Rdf12SelectedMap {
        self.map
    }

    /// Stream every literal of `graph`, nested triple-term literals included, and
    /// hand each selected lexical violation to `violations`. Only literals with a
    /// selected datatype are read; every one reaches EOF.
    pub async fn inspect<G, A, V>(
        &mut self,
        graph: &G,
        access: &A,
        role: LiteralRole,
        traversal: OccurrenceLimits,
        occurrences: NonZeroU64,
        violations: &mut V,
    ) -> Result<(), Rdfs12SourceError<G::Term, G::Error>>
    where
        G: TripleSource,
        A: LiteralTermAccess<Term = G::Term, Error = G::Error>,
        V: ViolationSink<G::Term, G::Error>,
    {
        let roots = graph
            .scan([None, None, None])
            .await
            .map_err(ReasoningError::Storage)?;
        let mut cursor = Rdf12LiteralOccurrences::new(roots, access, role, traversal);
        let mut seen = 0_u64;
        while let Some((occurrence, mut reader)) = cursor
            .next()
            .await
            .map_err(|error| Rdfs12SourceError::Literals(LiteralTypingError::Cursor(error)))?
        {
            if seen == occurrences.get() {
                return Err(Rdfs12SourceError::Literals(
                    LiteralTypingError::OccurrenceLimit,
                ));
            }
            seen += 1;
            crate::cooperative::checkpoint(seen).await;
            let rule = self
                .map
                .selected
                .find_rule(reader.metadata().datatype().as_str());
            let Some(rule) = rule else { continue };
            let before = self.budget.bytes;
            match self.value(&mut reader, Recognition::Selected).await {
                Ok(_) => {}
                Err(ValueError::Lexical(error)) => {
                    violations
                        .record(SelectedViolation {
                            rule,
                            occurrence,
                            lexical_bytes: self.budget.bytes - before,
                            error,
                        })
                        .await?;
                }
                Err(error) if self.refuses_one(&error) => {
                    violations.refused(rule, occurrence, error).await?;
                }
                Err(error) => {
                    return Err(Rdfs12SourceError::Literals(
                        LiteralTypingError::NumericValue { occurrence, error },
                    ));
                }
            }
        }
        Ok(())
    }

    /// Stream every selected source literal, nested ones included; record each
    /// ill-typed one. Returns whether any was found.
    pub async fn inspect_source<G, A, D>(
        &mut self,
        source: &G,
        access: &A,
        sink: &mut D,
        traversal: OccurrenceLimits,
        inspection: SourceLiteralLimits,
    ) -> Result<bool, Rdfs12SourceError<G::Term, G::Error>>
    where
        G: TripleSource,
        A: LiteralTermAccess<Term = G::Term, Error = G::Error>,
        D: Rdf12SourceDiagnosticSink<Term = G::Term, Error = G::Error>,
    {
        let mut violations = SourceViolations {
            sink,
            found: 0,
            limit: inspection.diagnostics().get(),
        };
        self.inspect(
            source,
            access,
            LiteralRole::Source,
            traversal,
            inspection.occurrences(),
            &mut violations,
        )
        .await?;
        Ok(violations.found != 0)
    }

    /// Whether the error is a bound of the literal that was read, so that other
    /// literals can still be read.
    pub fn refuses_one<E>(&self, error: &ValueError<E>) -> bool {
        match error {
            ValueError::Interpretation(_) => true,
            ValueError::Bytes => {
                self.budget.maximum_total - self.start > self.budget.maximum_literal as u64
            }
            _ => false,
        }
    }

    /// Read one literal through EOF and interpret it, if recognized.
    pub async fn value<R: LiteralReader>(
        &mut self,
        reader: &mut R,
        recognition: Recognition,
    ) -> Result<Option<RdfSelectedValue>, ValueError<R::Error>> {
        self.start = self.budget.bytes;
        let value = values::inspect(
            reader,
            self.map.selected,
            recognition,
            &mut self.budget,
            &mut self.work,
        )
        .await;
        if value.as_ref().map_or(true, Option::is_some) {
            self.report.literals += 1;
        }
        self.report.lexical_bytes = self.budget.bytes;
        value
    }
}

// Records each source violation in the caller's diagnostic sink, capped.
struct SourceViolations<'a, D> {
    sink: &'a mut D,
    found: u64,
    limit: u64,
}
impl<D: Rdf12SourceDiagnosticSink> ViolationSink<D::Term, D::Error> for SourceViolations<'_, D> {
    async fn record(
        &mut self,
        violation: SelectedViolation<D::Term>,
    ) -> Result<(), Rdfs12SourceError<D::Term, D::Error>> {
        if self.found == self.limit {
            return Err(Rdfs12SourceError::DiagnosticLimit);
        }
        self.sink
            .record(Rdf12SourceDiagnostic::SelectedIllTypedLiteral {
                rule: violation.rule,
                occurrence: violation.occurrence,
                lexical_bytes: violation.lexical_bytes,
                error: violation.error,
            })
            .await
            .map_err(ReasoningError::Storage)?;
        self.found += 1;
        Ok(())
    }
}
