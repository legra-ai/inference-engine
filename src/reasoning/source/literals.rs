use super::{
    Rdf12SourceDiagnostic, Rdf12SourceDiagnosticSink, Rdfs12Source, Rdfs12SourceError,
    Rdfs12SourceReport, SourceLiteralLimits,
};
use crate::reasoning::{
    LiteralOccurrenceCursor, LiteralRole, LiteralTermAccess, LiteralTypingError, OccurrenceLimits,
    Rdf12LiteralOccurrences, Rdf12LiteralValidator, ReasoningError, ReasoningStore, TripleSource,
};

/// Stream every literal of one immutable graph through the default-map validator.
///
/// Each fully inspected lexical violation is recorded in the caller's sink. The
/// role selects source or target context; a target-context violation is not
/// source inconsistency. Retained state is the cursor and one bounded reader.
pub(crate) struct Rdf12LiteralPreflight {
    traversal: OccurrenceLimits,
    limits: SourceLiteralLimits,
    role: LiteralRole,
}
impl Rdf12LiteralPreflight {
    pub(crate) const fn new(
        traversal: OccurrenceLimits,
        limits: SourceLiteralLimits,
        role: LiteralRole,
    ) -> Self {
        Self {
            traversal,
            limits,
            role,
        }
    }

    pub(crate) async fn run<G, A, D>(
        &self,
        graph: &G,
        access: &A,
        sink: &mut D,
    ) -> Result<Rdfs12SourceReport, Rdfs12SourceError<G::Term, G::Error>>
    where
        G: TripleSource,
        A: LiteralTermAccess<Term = G::Term, Error = G::Error>,
        D: Rdf12SourceDiagnosticSink<Term = G::Term, Error = G::Error>,
    {
        Self::cancelled(access)?;
        let roots = graph
            .scan([None, None, None])
            .await
            .map_err(ReasoningError::Storage)?;
        let mut cursor = Rdf12LiteralOccurrences::new(roots, access, self.role, self.traversal);
        let limits = self.limits;
        let mut report = Rdfs12SourceReport::default();
        loop {
            Self::cancelled(access)?;
            let next = cursor
                .next()
                .await
                .map_err(|error| Rdfs12SourceError::Literals(LiteralTypingError::Cursor(error)))?;
            Self::cancelled(access)?;
            let Some((occurrence, mut reader)) = next else {
                return Ok(report);
            };
            if report.literals == limits.occurrences.get() {
                return Err(Rdfs12SourceError::Literals(
                    LiteralTypingError::OccurrenceLimit,
                ));
            }
            report.literals += 1;
            crate::cooperative::checkpoint(report.literals).await;
            Self::cancelled(access)?;
            let inspection = Rdf12LiteralValidator::new(limits.bytes - report.lexical_bytes)
                .inspect(&mut reader)
                .await
                .map_err(|error| {
                    Rdfs12SourceError::Literals(LiteralTypingError::Literal {
                        occurrence: occurrence.clone(),
                        error,
                    })
                })?;
            Self::cancelled(access)?;
            report.lexical_bytes += inspection.report.bytes;
            if let Some(violation) = inspection.violation {
                if report.diagnostics == limits.diagnostics.get() {
                    return Err(Rdfs12SourceError::DiagnosticLimit);
                }
                sink.record(Rdf12SourceDiagnostic::IllTypedLiteral {
                    occurrence,
                    lexical_bytes: inspection.report.bytes,
                    violation,
                })
                .await
                .map_err(ReasoningError::Storage)?;
                Self::cancelled(access)?;
                report.diagnostics += 1;
            }
        }
    }
    fn cancelled<A: LiteralTermAccess>(
        access: &A,
    ) -> Result<(), Rdfs12SourceError<A::Term, A::Error>> {
        if access.is_cancelled() {
            Err(ReasoningError::Cancelled.into())
        } else {
            Ok(())
        }
    }
}

impl Rdfs12Source {
    pub(super) async fn inspect_source<S, A, D>(
        &self,
        store: &mut S,
        access: &A,
        sink: &mut D,
    ) -> Result<Rdfs12SourceReport, Rdfs12SourceError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
        D: Rdf12SourceDiagnosticSink<Term = S::Term, Error = S::Error>,
    {
        if store.is_cancelled() {
            return Err(ReasoningError::Cancelled.into());
        }
        let source = store.snapshot().await.map_err(ReasoningError::Storage)?;
        let report = Rdf12LiteralPreflight::new(
            self.config.traversal,
            self.config.inspection,
            LiteralRole::Source,
        )
        .run(&source, access, sink)
        .await?;
        if store.is_cancelled() {
            return Err(ReasoningError::Cancelled.into());
        }
        Ok(report)
    }
}
