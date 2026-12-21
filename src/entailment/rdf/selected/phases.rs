use super::{SelectedReads, SelectedViolation, ViolationSink};
use crate::{
    entailment::rdf::{Rdf12Entailment, Rdf12EntailmentError, Rdf12Refutation},
    reasoning::{LiteralRole, LiteralTermAccess, Rdfs12SourceError, TripleSource},
};

impl Rdf12Entailment {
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
