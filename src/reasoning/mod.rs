//! Bounded forward execution of positive rule programs, such as the shared RDFS rules.
//!
//! Callers own immutable selected input, indexed scratch storage and publication.
//! This module never collects a graph, chooses graphs, or promotes partial output.

mod blocks;
pub(crate) mod bulk;
mod conflict;
mod consistency;
mod context;
mod counting;
mod engine;
mod equality;
mod equivalence;
mod join;
mod lists;
mod literal;
mod literal_selection;
mod literal_typing;
mod numeric_source;
mod occurrence;
mod occurrence_typing;
pub(crate) mod program;
mod proposition;
mod read_terms;
mod representatives;
mod round;
mod seeding;
mod singles;
mod source;
mod staging;
mod target;
mod types;

pub use blocks::{RuleBlock, RuleSelection};
pub(crate) use bulk::Review;
pub use bulk::{LiteralTyping, Roots, RoundStep, RuleRound};
pub use conflict::{
    DatatypeConflict, DatatypeConflictError, DatatypeConflictLimits, DatatypeConflictReport,
    DatatypeConflictSink, NumericDatatypeConflict, NumericDatatypeConflictChecker,
    NumericDatatypeConflictSink, Rdf12DatatypeConflictChecker,
};
pub use consistency::{
    Cardinality, OwlInconsistencyRule, OwlPairRule, OwlViolation, OwlViolationSink, PairRound,
};
pub(crate) use consistency::{OwlViolations, PairLists, PairName, PairNames};
pub use context::{
    Rdfs12Context, Rdfs12ContextConfig, Rdfs12ContextError, Rdfs12ContextOutcome,
    Rdfs12TargetConfig, Rdfs12TargetReport,
};
pub use engine::Reasoner;
pub(crate) use equality::EqualityConflicts;
pub use equality::{EqualityConflict, EqualityConflictReason, EqualityRound};
pub(crate) use equality::{EqualityVocabulary, FirstConflict, SingleName};
pub use equivalence::{RepresentativeError, RepresentativeStore};
#[cfg(test)]
pub(crate) use lists::Kept;
#[cfg(feature = "cli")]
pub(crate) use lists::{KeptList, ListReader};
pub use lists::{ListRound, MalformedList};
pub use literal::{
    LexicalViolation, LiteralError, LiteralInspection, LiteralReader, LiteralReport,
    Rdf12LiteralValidator,
};
pub use literal_selection::LiteralRuleSelection;
pub(crate) use literal_typing::numeric::NumericInspection;
pub use literal_typing::{
    LiteralCursorError, LiteralOccurrence, LiteralOccurrenceCursor, LiteralOccurrenceRead,
    LiteralRole, LiteralTermAccess, LiteralTypingError, LiteralTypingLimits, LiteralTypingReport,
    NumericLiteralDiagnostic, NumericLiteralReport, NumericLiteralTyper, Rdf12LiteralOccurrences,
    Rdf12LiteralTyper,
};
pub use occurrence::{
    OccurrenceError, OccurrenceLimits, OccurrencePath, Rdf12OccurrenceCursor, TermOccurrence,
    TermPosition,
};
pub use occurrence_typing::{OccurrenceTypingError, OccurrenceTypingReport, Rdf12OccurrenceTyper};
pub use program::{ProgramError, RuleProgram, RuleReference};
pub use proposition::{PropositionLimits, PropositionReport, Rdf12PropositionConstructor};
pub use seeding::Rdf12AxiomSeeder;
pub(crate) use source::{ConflictSink, ContainerVocabulary, Rdf12LiteralPreflight};
pub use source::{
    Rdf12ContainerAccess, Rdf12SourceDiagnostic, Rdf12SourceDiagnosticSink, Rdfs12Source,
    Rdfs12SourceConfig, Rdfs12SourceError, Rdfs12SourceOutcome, Rdfs12SourceReport,
    SourceLiteralLimits,
};
pub(crate) use staging::Staging;
pub use target::{
    Rdf12TargetConstructor, TargetConstructionError, TargetConstructionLimits,
    TargetConstructionReport,
};
pub use types::{
    AxiomFamily, Evidence, ExecutionProfile, Inference, Limit, Premises, ProfileError,
    ReasoningError, RunLimits, RunReport,
};

use std::{error::Error, future::Future};

/// A fallible, bounded cursor over an immutable snapshot's matching tuples.
pub trait TripleCursor: Send {
    /// Caller-owned exact RDF term identity; scoped blanks must remain distinct.
    type Term: Clone + Eq + Send + Sync;
    /// Read failures, including cancellation, must never become end of stream.
    type Error: Error + Send + Sync + 'static;
    /// Read at most one tuple. Drop must release/cancel the underlying read.
    fn next(&mut self)
    -> impl Future<Output = Result<Option<[Self::Term; 3]>, Self::Error>> + Send;
}

/// One immutable round view of selected assertions plus staged consequences.
///
/// Scans must be bounded and match every supplied term exactly. The view and
/// its cursors remain valid while the caller inserts into the separate store.
/// No ordering is required; set closure is independent of scan order. The first
/// retained proof can differ between orders and is not a canonical explanation.
pub trait TripleSource: Send + Sync {
    /// Exact term type, without lexical/value normalization by the executor.
    type Term: Clone + Eq + Send + Sync;
    /// Backend read error.
    type Error: Error + Send + Sync + 'static;
    /// Owned cursor, independent of subsequent store writes.
    type Cursor: TripleCursor<Term = Self::Term, Error = Self::Error>;
    /// Open a scan/probe; `None` is a wildcard in subject/predicate/object order.
    fn scan(
        &self,
        pattern: [Option<Self::Term>; 3],
    ) -> impl Future<Output = Result<Self::Cursor, Self::Error>> + Send;
    /// Open a scan in place of one that is not needed any more. `previous` is a cursor of
    /// this source.
    ///
    /// A source can use it to find rows near those that it read last. The default opens
    /// a new cursor.
    fn scan_again(
        &self,
        previous: Self::Cursor,
        pattern: [Option<Self::Term>; 3],
    ) -> impl Future<Output = Result<Self::Cursor, Self::Error>> + Send {
        drop(previous);
        self.scan(pattern)
    }
    /// Open a scan over only the rows that `earlier`, a previous snapshot of the
    /// same store, does not have. `None` means that this source cannot tell them
    /// apart, which is the default.
    ///
    /// The executor then finds new consequences by reading only new premises.
    /// Without it, each round applies every rule to the whole store again.
    /// The rows must be exact: leaving one out loses consequences.
    fn scan_added(
        &self,
        earlier: &Self,
        pattern: [Option<Self::Term>; 3],
    ) -> impl Future<Output = Result<Option<Self::Cursor>, Self::Error>> + Send {
        let _ = (earlier, pattern);
        async { Ok(None) }
    }
    /// Open a scan over the rows that a phase needs, if this source can tell them
    /// from the others. More rows than asked for are allowed, fewer are not. The
    /// default is `None`; the phase then reads every row.
    fn scan_roots(
        &self,
        roots: Roots,
    ) -> impl Future<Output = Result<Option<Self::Cursor>, Self::Error>> + Send {
        let _ = roots;
        async { Ok(None) }
    }
}

/// Backend capabilities for one fresh, isolated inference attempt.
///
/// Initially expose only the caller's selected asserted snapshot, never earlier
/// inferred output. Explicit axiom seeding may precede rule execution within
/// the same fresh attempt. Scratch facts must spill to caller-owned indexed storage;
/// no method may buffer a graph-sized relation. Each snapshot freezes the union
/// as of its creation; subsequent insertions are visible in the next snapshot.
///
/// On any error the caller must discard/abort staged output. A successful run
/// grants no publication authority: callers still check input currentness and
/// atomically promote their owned inference contribution. Recompute from fresh
/// assertions after deletion. The executor never mutates asserted input.
pub trait ReasoningStore: Send {
    /// Exact RDF term identity; database IDs and backend RDF terms both work.
    type Term: Clone + Eq + Send + Sync;
    /// Backend failure propagated without substituting an empty relation.
    type Error: Error + Send + Sync + 'static;
    /// Owned immutable view supporting concurrent outer/inner read cursors.
    type Snapshot: TripleSource<Term = Self::Term, Error = Self::Error>;
    /// Resolve a full rule-constant IRI as an IRI, never as a plain string literal.
    fn resolve_iri(
        &mut self,
        iri: &str,
    ) -> impl Future<Output = Result<Self::Term, Self::Error>> + Send;
    /// Freeze selected assertions plus all currently staged inferred tuples.
    fn snapshot(&mut self) -> impl Future<Output = Result<Self::Snapshot, Self::Error>> + Send;
    /// Indexed membership in the current asserted-plus-staged union.
    fn contains(
        &mut self,
        triple: &[Self::Term; 3],
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
    /// Stage a novel inferred tuple with its first proof; assertions win duplicates.
    ///
    /// Return `true` only for a new inferred tuple. Preserve generalized tuples
    /// in scratch; do not silently drop terms or normalize literal lexical forms.
    fn insert_inferred(
        &mut self,
        inference: Inference<Self::Term>,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
    /// Stage an inference without waiting to learn whether it is new.
    ///
    /// Returns how many staged tuples were found to be new since the previous call
    /// of `stage` or `settle`; the outcome of this call can still be missing.
    /// Tuples that [`Self::insert_inferred`] reported are not counted again. A store
    /// behind a queue overrides this to accept the next tuple while it is still
    /// writing earlier ones. It must bound that queue and suspend the caller when
    /// the queue is full. Later operations must observe every staged tuple.
    ///
    /// The default waits for each outcome.
    fn stage(
        &mut self,
        inference: Inference<Self::Term>,
    ) -> impl Future<Output = Result<u64, Self::Error>> + Send {
        async move {
            Ok(u64::from(
                !self.contains(&inference.triple).await? && self.insert_inferred(inference).await?,
            ))
        }
    }
    /// Wait for the outcome of every staged tuple and return the count of new ones
    /// that no earlier call returned. A store that overrides `stage` overrides this.
    fn settle(&mut self) -> impl Future<Output = Result<u64, Self::Error>> + Send {
        async { Ok(0) }
    }
    /// Begin to derive a whole round of rules in bulk, if this store can.
    ///
    /// A store that knows its own indexes can join them faster than the executor
    /// can one row at a time. It evaluates the clauses that the executor compiled
    /// from the shared definitions, so there is still one definition of each rule.
    /// After `true`, the executor calls [`Self::next_step`] until the round is done.
    /// The default, `false`, leaves the joins to the executor.
    fn begin_round(
        &mut self,
        round: RuleRound<'_, Self::Snapshot>,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
        let _ = round;
        async { Ok(false) }
    }
    /// Begin to make terms equal, if this store can keep one representative for each
    /// class of equal terms.
    ///
    /// The store finds the terms that the added facts make equal: by `owl:sameAs`, and
    /// by functional and inverse functional properties. It chooses a representative
    /// for each class, and replaces every fact about another member by the same fact
    /// about the representative. Later snapshots and [`Self::resolve_iri`] have
    /// representatives only, and [`TripleSource::scan_added`] has the facts that
    /// changed. Each term of a fact also gets the fact that it equals itself.
    ///
    /// After `true`, the executor calls [`Self::next_step`] until the store is done, and
    /// does not apply the rules of the block `owl-equality` any more. The default is
    /// `false`: equality is then derived by these rules.
    fn begin_equality(
        &mut self,
        round: EqualityRound<'_, Self::Snapshot>,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
        let _ = round;
        async { Ok(false) }
    }
    /// Begin to compare the members of lists such as those of `owl:AllDisjointClasses`, if
    /// this store can do that in bulk.
    ///
    /// The store reports each list that is malformed as [`Self::malformed_list`] does.
    /// After `true`, the executor calls [`Self::next_step`] until the store is done, and
    /// every pair of facts that contradict each other comes as a [`RoundStep::Review`].
    /// The default, `false`, leaves this to the executor. That compares every member with
    /// the others in time with the square of their number.
    fn begin_pairs(
        &mut self,
        round: PairRound<'_, Self::Snapshot>,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
        let _ = round;
        async { Ok(false) }
    }
    /// Begin to evaluate rules with a premise for each member of a list, for many lists
    /// together, if this store can. The answer has the places of the lists that need rules
    /// after [`Self::next_step`] is done, and the default, `None`, means all. A store around
    /// another one has to pass on every `begin_` method, or a run takes much longer.
    fn begin_lists(
        &mut self,
        round: ListRound<'_, Self::Snapshot>,
    ) -> impl Future<Output = Result<Option<Vec<usize>>, Self::Error>> + Send {
        let _ = round;
        async { Ok(None) }
    }
    /// The next event of what [`Self::begin_round`], [`Self::begin_equality`],
    /// [`Self::begin_pairs`] or [`Self::begin_lists`] accepted.
    fn next_step(
        &mut self,
    ) -> impl Future<Output = Result<RoundStep<Self::Term>, Self::Error>> + Send {
        async { Ok(RoundStep::Done { matches: 0 }) }
    }
    /// Type every literal of a graph by each datatype of the map that contains its
    /// value, if this store knows [`LiteralDatatypes`] of its literals. Returns how
    /// many typings are new. A literal without a known value gets no typing.
    ///
    /// The default is `None`; the executor then reads and types each literal.
    ///
    /// [`LiteralDatatypes`]: crate::entailment::LiteralDatatypes
    fn type_literals(
        &mut self,
        typing: LiteralTyping<'_, Self::Snapshot>,
    ) -> impl Future<Output = Result<Option<u64>, Self::Error>> + Send {
        let _ = typing;
        async { Ok(None) }
    }
    /// What number a literal is as the maximum of a cardinality restriction.
    /// [`Cardinality::of`] tells it from the lexical form and the datatype.
    ///
    /// The inconsistency rules ask it for each literal that a restriction has as its
    /// maximum. The default is [`Cardinality::Unknown`], which ends such a run with
    /// [`ReasoningError::UnknownCardinality`]: no contradiction is missed silently.
    fn cardinality(
        &mut self,
        literal: &Self::Term,
    ) -> impl Future<Output = Result<Cardinality, Self::Error>> + Send {
        let _ = literal;
        async { Ok(Cardinality::Unknown) }
    }
    /// A fact says that something has a list, and what it has is no list. No rule about
    /// lists used it. The executor calls this for each such fact when nothing new
    /// follows any more. An error ends the attempt; the default is to go on.
    fn malformed_list(
        &mut self,
        statement: [Self::Term; 3],
        reason: MalformedList,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send {
        let _ = (statement, reason);
        async { Ok(()) }
    }
    /// Whether this attempt is cancelled/superseded. Awaited operations must also
    /// support cancellation through the backend's own error/control boundary.
    fn is_cancelled(&self) -> bool;
}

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

pub use numeric_source::{
    NumericSourceDiagnostic, Rdfs12NumericSource, Rdfs12NumericSourceOutcome,
    Rdfs12NumericSourceReport,
};
