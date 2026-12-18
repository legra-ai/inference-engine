use super::{Rdf12SelectedMap, Rdf12SelectedReport};
use crate::{
    entailment::numeric::values::{self, LexicalBudget, Recognition, ValueError, Work},
    reasoning::{
        LiteralOccurrence, LiteralOccurrenceCursor, LiteralReader, LiteralRole, LiteralTermAccess,
        LiteralTypingError, OccurrenceLimits, Rdf12LiteralOccurrences, Rdfs12SourceError,
        ReasoningError, TripleSource,
    },
};
use rdf_reasoning::{RdfSelectedDatatype, RdfSelectedValue, RdfSelectedValueError};
use std::num::NonZeroU64;

/// One selected literal whose lexical form has no value.
pub(in crate::entailment::rdf) struct SelectedViolation<T> {
    pub rule: RdfSelectedDatatype,
    pub occurrence: LiteralOccurrence<T>,
    pub lexical_bytes: u64,
    pub error: RdfSelectedValueError,
}

/// Receives each selected lexical violation of one inspected graph.
pub(in crate::entailment::rdf) trait ViolationSink<T, E>: Send {
    fn record(
        &mut self,
        violation: SelectedViolation<T>,
    ) -> impl Future<Output = Result<(), Rdfs12SourceError<T, E>>> + Send;
}

/// Attempt-wide selected value reads: one lexical budget and one work budget.
pub(in crate::entailment::rdf) struct SelectedReads {
    map: Rdf12SelectedMap,
    budget: LexicalBudget,
    work: Work,
    pub report: Rdf12SelectedReport,
}
impl SelectedReads {
    pub fn new(map: Rdf12SelectedMap) -> Self {
        Self {
            map,
            budget: LexicalBudget::new(map.values),
            work: Work::new(map.work.get()),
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
                Err(error) => {
                    return Err(Rdfs12SourceError::Literals(
                        LiteralTypingError::NumericValue { occurrence, error },
                    ));
                }
            }
        }
        Ok(())
    }

    /// Read one literal through EOF and interpret it, if recognized.
    pub async fn value<R: LiteralReader>(
        &mut self,
        reader: &mut R,
        recognition: Recognition,
    ) -> Result<Option<RdfSelectedValue>, ValueError<R::Error>> {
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
