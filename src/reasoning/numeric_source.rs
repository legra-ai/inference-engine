//! Source-only composition of shared numeric metadata, axioms, core and diagnostics.
use super::{
    DatatypeConflictReport, LiteralRole, LiteralTermAccess, LiteralTypingLimits,
    NumericDatatypeConflict, NumericDatatypeConflictChecker, NumericDatatypeConflictSink,
    NumericLiteralDiagnostic, NumericLiteralReport, NumericLiteralTyper, Rdf12AxiomSeeder,
    Rdf12ContainerAccess, Rdf12LiteralOccurrences, Rdf12SourceDiagnostic,
    Rdf12SourceDiagnosticSink, Rdf12TripleTermStore, Rdf12WitnessStore, Rdfs12Source,
    Rdfs12SourceConfig, Rdfs12SourceError, Rdfs12SourceOutcome, Rdfs12SourceReport, ReasoningError,
    TripleSource,
};
use crate::entailment::NumericValueLimits;
use rdf_reasoning::RdfNumericLiteralRuleId as N;
use serde::{Deserialize, Serialize};
use std::{error::Error, marker::PhantomData, num::NonZeroU64};

/// One fully inspected source-only contradiction; retain input/map identities alongside it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum NumericSourceDiagnostic<T> {
    /// Selected/default lexical form has no prescribed value.
    Literal(NumericLiteralDiagnostic<T>),
    /// Shared mandatory-default source contradiction.
    Default(Rdf12SourceDiagnostic<T>),
    /// Shared selected-numeric/default disjointness clause.
    Datatype(NumericDatatypeConflict<T>),
}
/// Completed phase observations, never a full consistency certificate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rdfs12NumericSourceReport<T> {
    /// Complete original-source literal inspection and selected typing.
    pub literals: NumericLiteralReport<T>,
    /// Completed default-map source preparation, if reached.
    pub source: Option<Rdfs12SourceReport>,
    /// Selected-numeric/default source conflict scan, if reached.
    pub conflicts: Option<DatatypeConflictReport>,
}
/// Source preparation outcome; zero supported diagnostics does not prove consistency.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Rdfs12NumericSourceOutcome<T> {
    /// All selected phases completed without these supported contradictions.
    Prepared(Rdfs12NumericSourceReport<T>),
    /// A complete source-only contradiction forbids promotion of this attempt.
    Conflicting {
        /// Complete observations of the phases reached.
        report: Rdfs12NumericSourceReport<T>,
        /// First witness; later phase errors invalidate any pending witness.
        diagnostic: NumericSourceDiagnostic<T>,
    },
}
/// Compose existing bounded services over fresh caller-owned unpublished scratch.
/// Input is exactly the selected asserted source, with no prior closure or target.
/// Numeric literal/axiom phases use their stated cumulative bounds; source rounds
/// and the final shared conflict scan use `config`'s phase budgets. The backend
/// owns attempt-wide scratch/dictionary/I/O limits and atomic promotion or abort.
/// This operation adds no CLI profile and does not certify full RDFS consistency.
pub struct Rdfs12NumericSource {
    selected: [Option<N>; 2],
    config: Rdfs12SourceConfig,
    values: NumericValueLimits,
    work: NonZeroU64,
}
impl Rdfs12NumericSource {
    /// Select optional meanings explicitly; encountering datatype IRIs never selects them.
    pub fn new(
        selected: &[N],
        config: Rdfs12SourceConfig,
        values: NumericValueLimits,
        maximum_work: NonZeroU64,
    ) -> Self {
        Self {
            selected: [
                selected.contains(&N::Integer).then_some(N::Integer),
                selected.contains(&N::Decimal).then_some(N::Decimal),
            ],
            config,
            values,
            work: maximum_work,
        }
    }
    /// Inspect original literals, type selected values, seed shared class declarations,
    /// complete the existing source core and then execute shared disjointness clauses.
    /// All phase cursors drain through EOF. Target context must be added only later.
    ///
    /// # Errors
    /// Any read/write, metadata/UTF-8, native interpretation, cancellation or phase
    /// limit failure invalidates the entire attempt, including staged facts and diagnostics.
    pub async fn run<S, A>(
        &self,
        store: &mut S,
        access: &A,
    ) -> Result<Rdfs12NumericSourceOutcome<S::Term>, Rdfs12SourceError<S::Term, S::Error>>
    where
        S: Rdf12WitnessStore + Rdf12TripleTermStore,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error> + Rdf12ContainerAccess,
    {
        // bounded: exactly two optional datatype keys, never a graph/value catalogue.
        let selected: Vec<_> = self.selected.into_iter().flatten().collect();
        let source = store.snapshot().await.map_err(ReasoningError::Storage)?;
        let roots = source
            .scan([None, None, None])
            .await
            .map_err(ReasoningError::Storage)?;
        let mut cursor =
            Rdf12LiteralOccurrences::new(roots, access, LiteralRole::Source, self.config.traversal);
        let limits = LiteralTypingLimits::new(
            self.config.literals.occurrences,
            self.config.literals.inferred,
            self.values.maximum_total,
        );
        let literals = NumericLiteralTyper::new(
            &selected,
            limits,
            self.values.maximum_literal,
            self.work,
            LiteralRole::Source,
        )
        .expect("NumericValueLimits already validated the per-value bound")
        .run(store, &mut cursor)
        .await
        .map_err(Rdfs12SourceError::Literals)?;
        let mut report = Rdfs12NumericSourceReport {
            literals,
            source: None,
            conflicts: None,
        };
        if let Some(diagnostic) = report.literals.first_diagnostic.clone() {
            return Ok(Rdfs12NumericSourceOutcome::Conflicting {
                report,
                diagnostic: NumericSourceDiagnostic::Literal(diagnostic),
            });
        }
        let mut seeds = Rdf12AxiomSeeder::new(self.config.axioms);
        for id in &selected {
            seeds.seed_numeric(store, *id).await?;
        }
        let mut first = First::<S::Term, S::Error> {
            value: None,
            error: PhantomData,
        };
        match Rdfs12Source::new(self.config)
            .run(store, access, &mut first)
            .await?
        {
            Rdfs12SourceOutcome::Conflicting(source) => {
                report.source = Some(source);
                let diagnostic = first
                    .value
                    .expect("completed source conflict delivers a diagnostic to its sink");
                return Ok(Rdfs12NumericSourceOutcome::Conflicting { report, diagnostic });
            }
            Rdfs12SourceOutcome::Prepared(source) => report.source = Some(source),
        }
        report.conflicts = Some(
            NumericDatatypeConflictChecker::new(&selected, self.config.conflicts)
                .run(store, LiteralRole::Source, &mut first)
                .await
                .map_err(Rdfs12SourceError::Conflicts)?,
        );
        if store.is_cancelled() || access.is_cancelled() {
            return Err(ReasoningError::Cancelled.into());
        }
        Ok(match first.value {
            Some(diagnostic) => Rdfs12NumericSourceOutcome::Conflicting { report, diagnostic },
            None => Rdfs12NumericSourceOutcome::Prepared(report),
        })
    }
}
// bounded: one retained witness; every checker still drains its whole selected phase.
struct First<T, E> {
    value: Option<NumericSourceDiagnostic<T>>,
    error: PhantomData<E>,
}
impl<T: Clone + Eq + Send + Sync, E: Error + Send + Sync + 'static> Rdf12SourceDiagnosticSink
    for First<T, E>
{
    type Term = T;
    type Error = E;
    async fn record(&mut self, diagnostic: Rdf12SourceDiagnostic<T>) -> Result<(), E> {
        if self.value.is_none() {
            self.value = Some(NumericSourceDiagnostic::Default(diagnostic));
        }
        Ok(())
    }
}
impl<T: Clone + Eq + Send + Sync, E: Error + Send + Sync + 'static> NumericDatatypeConflictSink
    for First<T, E>
{
    type Term = T;
    type Error = E;
    async fn record(&mut self, diagnostic: NumericDatatypeConflict<T>) -> Result<(), E> {
        if self.value.is_none() {
            self.value = Some(NumericSourceDiagnostic::Datatype(diagnostic));
        }
        Ok(())
    }
}
