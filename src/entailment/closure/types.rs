use super::Rdfs12ClosureError;
use crate::reasoning::{
    LiteralTypingLimits, OccurrenceLimits, RunLimits, RunReport, SourceLiteralLimits,
};
use serde::{Deserialize, Serialize};
use std::num::{NonZeroU32, NonZeroU64};

/// Explicit serialized budgets for one RDFS closure attempt; no defaults.
///
/// Exhausting any of them is an error: a partial closure is never reported as
/// complete.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rdfs12ClosureConfig {
    /// Cumulative novel ground, container, datatype and nonempty-class axioms.
    pub axioms: NonZeroU64,
    /// Caps for each run of the fourteen structural rules. Its novel-tuple cap
    /// also bounds the resource and property typing of appearing terms.
    pub structural: RunLimits,
    /// Depth, appearance and work caps for each traversal of the graph.
    pub traversal: OccurrenceLimits,
    /// Caps of the literal inspection that precedes every write.
    pub inspection: SourceLiteralLimits,
    /// Literal typing occurrence, output and lexical-byte caps.
    pub literals: LiteralTypingLimits,
    /// Maximum owned metadata bytes for one classified container IRI.
    pub iri_bytes: NonZeroU32,
}

/// Whether [`super::Rdfs12PropositionView`] answers every triple-term typing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PropositionTypings {
    /// The view adds every consequence of `rdfs14`.
    #[default]
    Complete,
    /// The graph makes every proposition a datatype, a container membership
    /// property or a literal value of a mapped datatype. Those typings have
    /// consequences for the triples of one triple term that the view omits.
    Partial,
}

/// Counters of one completed closure attempt.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rdfs12ClosureReport {
    /// Novel ground, container, datatype and nonempty-class axioms.
    pub seeded: u64,
    /// All novel tuples of the closure, axioms included.
    pub inferred: u64,
    /// Literal appearances inspected in the source.
    pub literals: u64,
    /// Lexical bytes streamed, repeated inspections included.
    pub lexical_bytes: u64,
    /// Counters summed over every run of the structural rules.
    pub structural: RunReport,
    /// Resources whose mapped datatypes leave a finite or a divided set of values.
    ///
    /// Each can be forced to equal another resource or literal, or its
    /// consequences can differ between the parts. The closure omits what
    /// follows only from checking those cases, and so can an inconsistency.
    /// Zero means that no such consequence exists.
    pub confined: u64,
    /// Whether triple-term typings can be answered completely on demand.
    pub propositions: PropositionTypings,
}

/// Completed closure attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Rdfs12ClosureOutcome {
    /// The store holds the source and its finite closure.
    Closed(Rdfs12ClosureReport),
    /// No interpretation satisfies the source; the caller's sink holds the
    /// witness. The store holds a partial closure: discard it.
    Inconsistent(Rdfs12ClosureReport),
}
impl Rdfs12ClosureReport {
    pub(super) fn add<T, E>(
        &mut self,
        counter: impl FnOnce(&mut Self) -> &mut u64,
        count: u64,
    ) -> Result<(), Rdfs12ClosureError<T, E>> {
        let counter = counter(self);
        *counter = counter
            .checked_add(count)
            .ok_or(Rdfs12ClosureError::CounterOverflow)?;
        Ok(())
    }
}
