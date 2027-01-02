//! Bounded forward execution of rule programs, such as the shared RDFS rules.
//!
//! Callers own immutable selected input, indexed scratch storage and publication.
//! This module never collects a graph, chooses graphs, or promotes partial output.

mod blocks;
pub(crate) mod bulk;
mod conflict;
mod consistency;
mod context;
mod counting;
mod course;
mod engine;
mod equality;
mod equivalence;
mod join;
mod lists;
mod literal;
mod literal_selection;
mod literal_typing;
mod negation;
mod numeric_source;
mod occurrence;
mod occurrence_typing;
mod profile;
pub(crate) mod program;
mod proposition;
mod read_terms;
mod representatives;
mod round;
mod scan;
mod seeding;
mod singles;
mod source;
mod staging;
mod stores;
mod target;
mod triple_terms;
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
pub(crate) use consistency::{OwlViolations, PairNames};
#[cfg(feature = "engine")]
pub(crate) use consistency::{PairLists, PairName};
pub use context::{
    Rdfs12Context, Rdfs12ContextConfig, Rdfs12ContextError, Rdfs12ContextOutcome,
    Rdfs12TargetConfig, Rdfs12TargetReport,
};
pub(crate) use course::LayeredReasoner;
pub use engine::Reasoner;
pub(crate) use equality::EqualityConflicts;
#[cfg(feature = "engine")]
pub(crate) use equality::SingleName;
pub use equality::{EqualityConflict, EqualityConflictReason, EqualityRound};
pub(crate) use equality::{EqualityVocabulary, FirstConflict};
pub use equivalence::{RepresentativeError, RepresentativeStore};
#[cfg(all(test, feature = "engine"))]
pub(crate) use lists::Kept;
#[cfg(feature = "engine")]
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
pub use negation::{NegationCheck, OverturnedNegation, OverturnedPart};
pub use occurrence::{
    OccurrenceError, OccurrenceLimits, OccurrencePath, Rdf12OccurrenceCursor, TermOccurrence,
    TermPosition,
};
pub use occurrence_typing::{OccurrenceTypingError, OccurrenceTypingReport, Rdf12OccurrenceTyper};
pub use profile::{ExecutionProfile, ProfileError};
pub use program::{
    BASE_TRIPLE_RELATION, ProgramError, RuleConstant, RulePart, RuleProgram, RuleReference,
};
#[cfg(feature = "engine")]
pub(crate) use program::{CONCLUDED_TRIPLE_RELATION, Focus, Layer, RelationsOrigin};
pub(crate) use program::{CONFORMING, CONSTRUCTED, LayeredProgram, SUBCLASSES};
pub use proposition::{PropositionLimits, PropositionReport, Rdf12PropositionConstructor};
pub use scan::{TripleCursor, TripleSource};
pub use seeding::Rdf12AxiomSeeder;
pub(crate) use source::{ConflictSink, ContainerVocabulary, Rdf12LiteralPreflight};
pub use source::{
    Rdf12ContainerAccess, Rdf12SourceDiagnostic, Rdf12SourceDiagnosticSink, Rdfs12Source,
    Rdfs12SourceConfig, Rdfs12SourceError, Rdfs12SourceOutcome, Rdfs12SourceReport,
    SourceLiteralLimits,
};
pub(crate) use staging::Staging;
pub use stores::{Rdf12TripleTermStore, Rdf12WitnessStore, ValueCaseStore};
pub use target::{
    Rdf12TargetConstructor, TargetConstructionError, TargetConstructionLimits,
    TargetConstructionReport,
};
pub use triple_terms::TripleTermParts;
pub use types::{
    AxiomFamily, Conclusions, Evidence, Inference, Limit, Premises, ReasoningError, RunLimits,
    RunReport,
};

use std::{error::Error, future::Future};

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
    /// The term for a constant of a program. A blank node is one of the program itself: the
    /// same label is the same node, and no node of the asserted graph.
    ///
    /// `None` if the store cannot have such a term. That ends the run with
    /// [`ReasoningError::UnsupportedConstant`]. The default knows only IRIs.
    fn resolve_constant(
        &mut self,
        constant: &RuleConstant,
    ) -> impl Future<Output = Result<Option<Self::Term>, Self::Error>> + Send {
        async move {
            match constant {
                RuleConstant::Iri(iri) => self.resolve_iri(iri.as_str()).await.map(Some),
                _ => Ok(None),
            }
        }
    }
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
    /// The store finds the terms that the added facts make equal: by `owl:sameAs`, by
    /// functional and inverse functional properties, by restrictions to one value, and by keys,
    /// which can have any number of properties. It chooses a representative
    /// for each class, and replaces every fact about another member by the same fact
    /// about the representative. Later snapshots and [`Self::resolve_iri`] have
    /// representatives only, and [`TripleSource::scan_added`] has the facts that
    /// changed. Each term of a fact also gets the fact that it equals itself.
    ///
    /// Terms inside triple terms count as their representatives too. A rule that looks into
    /// triple terms can then match without a fact that changed, so the store has to accept
    /// the rounds of such rules in [`Self::begin_round`].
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
    /// Add to each relation of a class with its subclasses that `program` reads those that the
    /// facts have by now. Returns whether there are new ones. Programs with such relations come
    /// only from this crate, for a store that has this.
    #[doc(hidden)]
    fn find_subclasses(
        &mut self,
        program: &RuleProgram,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
        let _ = program;
        async { Ok(false) }
    }
    /// Whether the rounds since the last call found new pairs of nodes that a property path
    /// connects. Rules read these in the next round. As with [`Self::find_subclasses`], only this
    /// crate has programs with paths.
    #[doc(hidden)]
    fn found_paths(&mut self) -> bool {
        false
    }
    /// Replace the rows in each relation of `program` for a condition or a query of SHACL rules by
    /// the nodes that conform and the triples that it makes, with the facts of now. As with [`Self::find_subclasses`], only this crate has such
    /// programs.
    #[doc(hidden)]
    fn evaluate_queries(
        &mut self,
        program: &RuleProgram,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send {
        let _ = program;
        async { Ok(()) }
    }
    /// Which kind of conclusions the next rules draw, for a store that treats them in different
    /// ways. `None` means no step of a program in steps. As with [`Self::find_subclasses`], only
    /// this crate has such programs.
    #[doc(hidden)]
    fn record_conclusions(&mut self, conclusions: Option<Conclusions>) {
        let _ = conclusions;
    }
    /// A store around this one does not take a conclusion of the present step, as no graph with it
    /// has a model.
    #[doc(hidden)]
    fn refuse_conclusion(
        &mut self,
        triple: &[Self::Term; 3],
    ) -> impl Future<Output = Result<(), Self::Error>> + Send {
        let _ = triple;
        async { Ok(()) }
    }
    /// The next two different literals with the same value, if this store compares values.
    ///
    /// The block `owl-equality` takes such literals as one term, by the clause `dt-eq`. The
    /// executor asks for them once, at the start of a run, until there are none left. All
    /// literals with one value have to be connected by these pairs, so `n` of them take at
    /// least `n - 1` pairs. Only the store decides what the same value is; the shared type
    /// `rdf_reasoning::NumericIdentityPolicy` has the choices for numbers. The default is `None`: each
    /// literal is then only equal to itself. A store with [`Self::begin_equality`] is not
    /// asked, and has to do this there.
    fn next_equal_values(
        &mut self,
    ) -> impl Future<Output = Result<Option<[Self::Term; 2]>, Self::Error>> + Send {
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
    /// [`Cardinality::of`] tells it from the lexical form and the datatype, and
    /// [`Cardinality::by_policy`] in a run with another choice of equal numbers.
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
    /// Find a negated premise that was true when a rule used it in [`Self::begin_round`],
    /// and that a later fact makes false. The executor asks once, when nothing new follows
    /// any more. A store that accepts rounds has to answer; for others the executor finds
    /// out by itself, and the default is `None`.
    fn find_overturned(
        &mut self,
        check: NegationCheck<'_, Self::Snapshot>,
    ) -> impl Future<Output = Result<Option<OverturnedNegation<Self::Term>>, Self::Error>> + Send
    {
        let _ = check;
        async { Ok(None) }
    }
    /// A later fact made a negated premise false that a rule had used. The run fails with
    /// [`ReasoningError::NegationOverturned`] after this call, since that conclusion cannot
    /// be taken back. The default does nothing.
    fn overturned(
        &mut self,
        negation: OverturnedNegation<Self::Term>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send {
        let _ = negation;
        async { Ok(()) }
    }
    /// Whether this attempt is cancelled/superseded. Awaited operations must also
    /// support cancellation through the backend's own error/control boundary.
    fn is_cancelled(&self) -> bool;
}

pub use numeric_source::{
    NumericSourceDiagnostic, Rdfs12NumericSource, Rdfs12NumericSourceOutcome,
    Rdfs12NumericSourceReport,
};
