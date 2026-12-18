use super::{SelectedReads, SelectedViolation, ViolationSink};
use crate::{
    entailment::rdf::{Rdf12Entailment, Rdf12EntailmentError, Rdf12Refutation},
    reasoning::{
        LiteralRole, LiteralTermAccess, Rdf12SourceDiagnostic, Rdf12SourceDiagnosticSink,
        Rdfs12SourceError, ReasoningError, TripleSource,
    },
};

impl Rdf12Entailment {
    /// Stream every selected source literal, nested ones included; record each
    /// ill-typed one. Returns whether any was found.
    pub(in crate::entailment::rdf) async fn inspect_selected_source<G, A, D>(
        &self,
        reads: &mut SelectedReads,
        source: &G,
        access: &A,
        sink: &mut D,
    ) -> Result<bool, Rdf12EntailmentError<G::Term, G::Error>>
    where
        G: TripleSource,
        A: LiteralTermAccess<Term = G::Term, Error = G::Error>,
        D: Rdf12SourceDiagnosticSink<Term = G::Term, Error = G::Error>,
    {
        let config = self.config;
        let mut violations = SourceViolations {
            sink,
            found: 0,
            limit: config.inspection.diagnostics().get(),
        };
        reads
            .inspect(
                source,
                access,
                LiteralRole::Source,
                config.traversal,
                config.inspection.occurrences(),
                &mut violations,
            )
            .await?;
        Ok(violations.found != 0)
    }

    /// The first ill-typed selected target literal, as a refutation.
    pub(in crate::entailment::rdf) async fn inspect_selected_target<G, A>(
        &self,
        reads: &mut SelectedReads,
        target: &G,
        access: &A,
    ) -> Result<Option<Rdf12Refutation<G::Term>>, Rdf12EntailmentError<G::Term, G::Error>>
    where
        G: TripleSource,
        A: LiteralTermAccess<Term = G::Term, Error = G::Error>,
    {
        let config = self.config;
        let mut first = FirstTargetViolation(None);
        reads
            .inspect(
                target,
                access,
                LiteralRole::TargetContext,
                config.traversal,
                config.inspection.occurrences(),
                &mut first,
            )
            .await?;
        Ok(first
            .0
            .map(|violation| Rdf12Refutation::IllTypedSelectedTargetLiteral {
                rule: violation.rule,
                occurrence: violation.occurrence,
                error: violation.error,
            }))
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

// bounded: retains only the first target violation.
struct FirstTargetViolation<T>(Option<SelectedViolation<T>>);
impl<T: Send, E> ViolationSink<T, E> for FirstTargetViolation<T> {
    async fn record(
        &mut self,
        violation: SelectedViolation<T>,
    ) -> Result<(), Rdfs12SourceError<T, E>> {
        if self.0.is_none() {
            self.0 = Some(violation);
        }
        Ok(())
    }
}
