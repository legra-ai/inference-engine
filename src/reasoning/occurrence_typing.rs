use super::{
    Evidence, Inference, LiteralRole, OccurrenceError, Rdf12OccurrenceCursor, ReasoningError,
    ReasoningStore, RuleProgram, Staging, TermOccurrence, TripleCursor,
    program::{Relation, Rule, Signature},
};
use crate::entailment::EntailmentTerms;
use rdf_reasoning::Rdf12OccurrenceRuleId;
use serde::{Deserialize, Serialize};
use std::{error::Error, fmt, num::NonZeroU64};

/// Completed counters for one immutable occurrence phase; not a closure claim.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OccurrenceTypingReport {
    /// Actual appearances inspected, including repeated keys at distinct paths.
    pub occurrences: u64,
    /// Novel RDF typing conclusions, excluding asserted/inferred duplicates.
    pub inferred: u64,
    /// Target triple-term appearances lacking an established resource fact.
    /// Their denotation must be established through construction, never assumed.
    pub deferred_triple_terms: u64,
}

/// Failure of the complete occurrence-typing phase; discard partial staging.
#[derive(Debug)]
#[non_exhaustive]
pub enum OccurrenceTypingError<E> {
    /// Explicit cursor role does not match the selected execution role.
    RoleMismatch {
        /// Phase's configured role.
        expected: LiteralRole,
        /// Cursor's configured role.
        actual: LiteralRole,
    },
    /// Root/decomposition/cancellation or traversal budget failed.
    Traversal(OccurrenceError<E>),
    /// Shared compilation, store, cancellation or output budget failed.
    Reasoning(ReasoningError<E>),
}
impl<E> From<ReasoningError<E>> for OccurrenceTypingError<E> {
    fn from(error: ReasoningError<E>) -> Self {
        Self::Reasoning(error)
    }
}
impl<E: fmt::Display> fmt::Display for OccurrenceTypingError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RoleMismatch { expected, actual } => write!(
                f,
                "occurrence role mismatch: expected {expected:?}, got {actual:?}"
            ),
            Self::Traversal(error) => error.fmt(f),
            Self::Reasoning(error) => error.fmt(f),
        }
    }
}
impl<E: Error + 'static> Error for OccurrenceTypingError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Traversal(error) => Some(error),
            Self::Reasoning(error) => Some(error),
            _ => None,
        }
    }
}

/// Execute shared rdfD2/rdfs4 over authoritative recursive appearances.
///
/// Source admits both clauses. Target context admits rdfs4 only, never predicate
/// typing, and defers new whole triple-term resource facts until construction
/// establishes their denotation. Atomic components are still traversed and typed.
/// The caller validates target literals before this phase, selects snapshots and schedules source
/// consistency before target augmentation. This phase does not close newly staged
/// triples recursively, inspect lexical payloads or construct proposition terms.
pub struct Rdf12OccurrenceTyper {
    inferred: NonZeroU64,
    role: LiteralRole,
    resource_typing: bool,
}
impl Rdf12OccurrenceTyper {
    /// Select strict novel-output cap and one explicit source/target-context role.
    /// The cursor independently bounds traversal, depth and inspected work.
    pub const fn new(inferred: NonZeroU64, role: LiteralRole) -> Self {
        Self {
            inferred,
            role,
            resource_typing: true,
        }
    }

    /// Select only source `rdfD2` for the RDF entailment regime.
    ///
    /// RDF interpretations need not satisfy RDFS `rdfs4`, so RDF closure must not
    /// stage `rdfs:Resource` membership. Target context has no RDF typing clause.
    pub const fn rdf_source(inferred: NonZeroU64) -> Self {
        Self {
            inferred,
            role: LiteralRole::Source,
            resource_typing: false,
        }
    }

    /// Stage typing facts with exact structural occurrence evidence.
    ///
    /// The cursor role is checked before any source read or compilation. RDF
    /// assertions spelling an auxiliary relation cannot bind that capability.
    /// Nested parents remain structural evidence, never asserted RDF premises.
    /// Keep scope/snapshot/source-graph origin alongside every retained proof.
    ///
    /// # Errors
    /// Role mismatch, traversal, compilation, cancellation, storage and output
    /// budget failures invalidate all partial output for the enclosing attempt.
    pub async fn run<S, A, C>(
        &self,
        store: &mut S,
        cursor: &mut Rdf12OccurrenceCursor<'_, A, C>,
    ) -> Result<OccurrenceTypingReport, OccurrenceTypingError<S::Error>>
    where
        S: ReasoningStore,
        A: EntailmentTerms<Term = S::Term, Error = S::Error>,
        C: TripleCursor<Term = S::Term, Error = S::Error>,
    {
        if cursor.role() != self.role {
            return Err(OccurrenceTypingError::RoleMismatch {
                expected: self.role,
                actual: cursor.role(),
            });
        }
        Self::cancel(store)?;
        // bounded: source selects two clauses; target context selects one.
        let ids: Vec<_> = Rdf12OccurrenceRuleId::ALL
            .iter()
            .copied()
            .filter(|id| self.selects(*id))
            .collect();
        let definitions = ids.iter().map(|id| id.definition()).collect();
        let program = RuleProgram::native(definitions, &Signature::OCCURRENCES)
            .map_err(ReasoningError::from)?;
        let program = program.resolve(store).await?;
        // bounded: as `ids`.
        let rules: Vec<_> = ids.into_iter().zip(program.into_rules()).collect();
        let mut report = OccurrenceTypingReport::default();
        let mut staging = Staging::new(self.inferred);
        loop {
            Self::cancel(store)?;
            let next = cursor
                .next()
                .await
                .map_err(OccurrenceTypingError::Traversal)?;
            Self::cancel(store)?;
            let Some(occurrence) = next else {
                staging.settle(store).await?;
                report.inferred = staging.inferred();
                return Ok(report);
            };
            report.occurrences += 1;
            for (id, rule) in &rules {
                let Some(triple) = occurrence.concludes(rule) else {
                    continue;
                };
                if self.role == LiteralRole::TargetContext
                    && cursor.current_is_triple_term()
                    && !store
                        .contains(&triple)
                        .await
                        .map_err(ReasoningError::Storage)?
                {
                    report.deferred_triple_terms += 1;
                    continue;
                }
                let inference = Inference {
                    triple,
                    evidence: Evidence::Occurrence {
                        rule: *id,
                        occurrence: occurrence.clone(),
                    },
                };
                staging.stage(store, inference).await?;
            }
        }
    }
    fn selects(&self, id: Rdf12OccurrenceRuleId) -> bool {
        match id {
            Rdf12OccurrenceRuleId::RdfD2 => self.role == LiteralRole::Source,
            Rdf12OccurrenceRuleId::Rdfs4 => self.resource_typing,
        }
    }
    fn cancel<S: ReasoningStore>(store: &S) -> Result<(), ReasoningError<S::Error>> {
        if store.is_cancelled() {
            Err(ReasoningError::Cancelled)
        } else {
            Ok(())
        }
    }
}

impl<T: Clone + Eq> TermOccurrence<T> {
    /// What a rule over the terms of a graph, or over their triples, says about this
    /// one. Each triple is met once, at its predicate.
    fn concludes(&self, rule: &Rule<T>) -> Option<[T; 3]> {
        match rule.premises[0].relation {
            Relation::AppearingTerm => rule.conclude(std::slice::from_ref(&self.term)),
            Relation::AppearingTriple if self.is_predicate() => rule.conclude(&self.parent),
            _ => None,
        }
    }
}
