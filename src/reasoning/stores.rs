//! What a store can do beside holding facts.
use super::ReasoningStore;
use std::future::Future;

/// Caller-owned fresh blank allocation for standard nonempty-class requirements.
///
/// Keep bindings in the isolated attempt's storage, keyed by semantic descriptor
/// and immutable scope. Allocation is independent of lexical representatives or
/// user-visible IRI minting; unsupported blank allocation must fail explicitly.
pub trait Rdf12WitnessStore: ReasoningStore {
    /// Resolve one fresh scoped RDF blank witness, reusing the persisted key for
    /// repeated calls with the same descriptor in this attempt. Standardize it
    /// apart from input and target blanks and witnesses in different attempts.
    /// Never return a fixed user IRI, Skolem IRI or chosen literal value.
    fn resolve_existential_blank(
        &mut self,
        id: rdf_reasoning::Rdf12ExistentialAxiomId,
    ) -> impl Future<Output = Result<Self::Term, Self::Error>> + Send;
    /// The closure of the empty graph under the datatype map of this attempt, if
    /// the store started with its rows. [`Self::resolve_existential_blank`] must
    /// then give the witnesses that these rows have.
    ///
    /// Every graph has these rows in its closure. A store that closes many graphs
    /// can derive them once. The default is `None`: they are derived.
    fn closed_axioms(
        &mut self,
    ) -> impl Future<Output = Result<Option<Self::Snapshot>, Self::Error>> + Send {
        async { Ok(None) }
    }
}

/// Separate spilled scratch for the value cases of one entailment attempt.
///
/// Under RDFS, equating two resources changes which rules apply, so each case
/// has its own consequences. They must not reach the attempt's shared store.
pub trait ValueCaseStore: ReasoningStore {
    /// Fresh indexed scratch in the same term-identity domain. It must spill to
    /// disk like its parent; only consequences of one case are written to it.
    type Case: ReasoningStore<Term = Self::Term, Error = Self::Error>;
    /// Open empty scratch for one case: no asserted or inferred tuples. The
    /// caller drops it before opening the next one. IRIs are always resolved and
    /// cancellation is always checked through the parent store.
    fn open_case(&mut self) -> impl Future<Output = Result<Self::Case, Self::Error>> + Send;
}

/// Explicit generalized triple-term construction in the caller's dictionary.
pub trait Rdf12TripleTermStore: ReasoningStore {
    /// Resolve a canonical subject/predicate/object triple term without asserting
    /// its contents. Preserve generalized keys, including literal predicates.
    /// Enforce actual substituted nesting and dictionary/resource limits here.
    /// Unsupported terms or exhausted limits must return an error, never a
    /// coerced term, omitted fact or alternate IRI representation.
    fn resolve_triple_term(
        &mut self,
        triple: [Self::Term; 3],
    ) -> impl Future<Output = Result<Self::Term, Self::Error>> + Send;
}
