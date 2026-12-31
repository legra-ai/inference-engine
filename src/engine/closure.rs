//! The complete RDFS closure of each graph, over the scratch storage.
use super::{
    contradictions::{Announce, Contradictions},
    datatypes::Mentions,
    evaluation::{Rules, Share},
    failure::EvaluationError,
    findings::Findings,
    id::Id,
    source::{Snapshot, Store},
    store::{Base, EncodedTerm},
    terms::Terms,
    validation::Validation,
};
use crate::{
    entailment::{
        NumericValueLimits, PropositionTypings, Rdf12SelectedMap, Rdfs12Closure,
        Rdfs12ClosureConfig, Rdfs12ClosureOutcome, ValueModelLimits,
    },
    reasoning::{
        Cardinality, Conclusions, EqualityRound, Inference, ListRound, LiteralTyping,
        LiteralTypingLimits, MalformedList, NegationCheck, OccurrenceLimits, OverturnedNegation,
        PairRound, Rdf12WitnessStore, ReasoningStore, RoundStep, RuleConstant, RuleProgram,
        RuleRound, RuleSelection, RunLimits, SourceLiteralLimits,
    },
};
use rdf_reasoning::{Rdf12ExistentialAxiomId, RdfMappedDatatypeSet, RdfSelectedDatatype};
use std::{
    collections::BTreeMap,
    io,
    num::{NonZeroU32, NonZeroU64},
    sync::Arc,
};
use xsd_datatypes::XSD_NUMERIC_INTERPRETATION_MAX_BYTES;

/// What the closures of a run left out.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ClosureNotes {
    /// Resources with few possible datatype values, which were not tried one by one.
    pub confined: u64,
    /// Whether triple terms have more RDFS consequences.
    pub partial_propositions: bool,
}

/// Closes graphs one at a time and sums their notes for the final statistics.
pub(super) struct Closures {
    closure: Rdfs12Closure,
    /// The same with the rules of the rule files, for the graphs of the input.
    programmed: Option<Rdfs12Closure>,
    /// The same for each part of a program that runs on drafts.
    // bounded: the layers of one finite program.
    parts: Vec<Rdfs12Closure>,
    /// The datatypes that the rule files mention.
    mentioned: Mentions,
    /// The datatypes whose literals have a value, and the limits of reading them.
    recognized: RdfMappedDatatypeSet,
    include_axioms: bool,
    steps: NonZeroU64,
    values: NumericValueLimits,
    models: ValueModelLimits,
    strict: Option<&'static dyn Announce>,
    notes: ClosureNotes,
    /// Closures of the empty graph that were computed. `None` if the output shows
    /// some of its rows, which then belong to each graph.
    // bounded: some maps.
    empty: Vec<(Mentions, Option<Arc<ClosedEmpty>>)>,
}
impl Closures {
    pub fn new(rules: &Rules, selection: &RuleSelection) -> Self {
        let limits = rules.limits;
        // The steps also bound every storage operation of the whole run.
        let (steps, inferred) = (limits.steps, limits.inferred);
        let bytes = limits.scratch_bytes.get();
        let config = Rdfs12ClosureConfig {
            axioms: inferred,
            structural: RunLimits::new(limits.rounds, inferred, steps),
            // A triple term at the maximum input depth still has components.
            traversal: OccurrenceLimits::new(limits.depth.saturating_add(1), steps, steps),
            inspection: SourceLiteralLimits::new(steps, NonZeroU64::MAX, bytes),
            literals: LiteralTypingLimits::new(steps, inferred, bytes),
            iri_bytes: NonZeroU32::try_from(limits.term_bytes).unwrap_or(NonZeroU32::MAX),
        };
        let closure = Rdfs12Closure::prepared(config, selection, |all| rules.reasoner(all));
        let program = rules.program.as_ref();
        let longest = limits.term_bytes.get();
        Self {
            programmed: program.map(|p| closure.clone().with_layers(p.rules.clone())),
            parts: program
                .map(|p| p.rules.drafts())
                .into_iter()
                .flatten()
                .map(|part| closure.clone().with_layers(part))
                .collect(),
            closure,
            mentioned: program.map(|p| p.mentions).unwrap_or_default(),
            recognized: rules.datatypes,
            include_axioms: rules.include_axioms,
            steps,
            values: NumericValueLimits::new(
                longest.min(XSD_NUMERIC_INTERPRETATION_MAX_BYTES),
                bytes,
            )
            .expect("the limit of a literal is within that of the interpreter"),
            // The closure runs no value cases, so only the typing cap applies.
            models: ValueModelLimits::new(
                NonZeroU32::MIN,
                NonZeroU32::MIN,
                NonZeroU64::MIN,
                inferred,
            ),
            strict: rules.strict,
            notes: ClosureNotes::default(),
            empty: Vec::new(),
        }
    }

    /// The closure under a map of the recognized datatypes among `mentioned`. What holds in
    /// every graph does not depend on the rule files.
    fn under(&self, mentioned: Mentions, share: Share) -> Rdfs12Closure {
        let programmed = match share {
            Share::All => self.programmed.as_ref(),
            Share::Part(part) => self.parts.get(part),
            Share::Nothing => None,
        };
        let map = Rdf12SelectedMap::new(
            mentioned.selected_among(self.recognized),
            self.values,
            self.steps,
            self.models,
        );
        let closure = programmed.unwrap_or(&self.closure);
        closure.clone().with_selected(map)
    }
    /// The datatypes to interpret in one graph. Those without consequences for the
    /// terms of the graph are needed for the complete closure only.
    fn relevant(&self, store: &Store, share: Share) -> Mentions {
        if self.include_axioms {
            Mentions(RdfMappedDatatypeSet::with_defaults(
                RdfSelectedDatatype::ALL,
            ))
        } else {
            let mentions = match share {
                Share::All | Share::Part(_) => store.graph.mentions.with(self.mentioned),
                Share::Nothing => store.graph.mentions,
            };
            mentions.consequential()
        }
    }

    /// Close one graph and record its findings. A strict run instead says why no
    /// interpretation satisfies the graph, and fails.
    pub async fn run(
        &mut self,
        store: Store,
        share: Share,
        validation: Option<&mut Validation>,
    ) -> Result<(), EvaluationError> {
        let mut store = Box::pin(self.derive(store, share)).await?;
        if let Some(validation) = validation {
            validation.check_closed(&mut store.graph).await?;
        }
        store.graph.complete().await?;
        Ok(())
    }
    /// The same, without the end: nothing that waits is written.
    pub async fn derive(&mut self, store: Store, share: Share) -> Result<Store, EvaluationError> {
        let mentions = self.relevant(&store, share);
        let empty = if self.include_axioms {
            None
        } else {
            self.empty(&store, mentions).await?
        };
        let store = ClosureStore {
            store,
            blanks: BTreeMap::new(),
            empty,
        };
        Ok(Box::pin(self.close(store, mentions, share)).await?.store)
    }
    /// The closure of the empty graph under a map, which every other one has.
    async fn empty(
        &mut self,
        store: &Store,
        mentions: Mentions,
    ) -> Result<Option<Arc<ClosedEmpty>>, EvaluationError> {
        /// Graphs of one input mostly mention the same datatypes.
        const KNOWN: usize = 16;
        if let Some((_, known)) = self.empty.iter().find(|(map, _)| *map == mentions) {
            return Ok(known.clone());
        }
        let empty = store.storage.base(mentions);
        let empty = ClosureStore {
            store: Store::new(store.storage.clone(), empty),
            blanks: BTreeMap::new(),
            empty: None,
        };
        let ClosureStore { store, blanks, .. } =
            Box::pin(self.close(empty, mentions, Share::Nothing)).await?;
        let base = store.graph.into_base().await?;
        let closed = base.map(|base| Arc::new(ClosedEmpty { base, blanks }));
        if self.empty.len() == KNOWN {
            self.empty.remove(0);
        }
        self.empty.push((mentions, closed.clone()));
        Ok(closed)
    }
    async fn close(
        &mut self,
        mut store: ClosureStore,
        mentions: Mentions,
        share: Share,
    ) -> Result<ClosureStore, EvaluationError> {
        let storage = store.store.storage.clone();
        let graph = store.store.graph.name;
        let terms = Terms {
            storage: storage.clone(),
            work: store.store.work.clone(),
        };
        let share = match store.store.graph.is_output() {
            true => share,
            false => Share::Nothing,
        };
        let closure = self.under(mentions, share);
        // A contradiction in a draft can be gone in the end.
        let is_draft = store.store.graph.is_draft();
        let report = if let Some(announce) = self.strict.filter(|_| !is_draft) {
            let mut conflicts = Contradictions::new(storage, graph, announce);
            let outcome = Box::pin(closure.run(&mut store, &terms, &mut conflicts)).await?;
            let Rdfs12ClosureOutcome::Closed(report) = outcome else {
                return Err(EvaluationError::Inconsistent {
                    is_described: conflicts.finish().await?,
                    graph: conflicts.words().graph(graph).await?,
                });
            };
            report
        } else {
            let mut findings = Findings { storage, graph };
            let closed = Box::pin(closure.run_tolerant(&mut store, &terms, &mut findings));
            closed.await?.closure
        };
        if is_draft {
            return Ok(store);
        }
        self.notes.confined = self.notes.confined.saturating_add(report.confined);
        self.notes.partial_propositions |= report.propositions == PropositionTypings::Partial;
        Ok(store)
    }

    pub const fn notes(&self) -> ClosureNotes {
        self.notes
    }
}

/// The closure of the empty graph under one datatype map.
struct ClosedEmpty {
    base: Base,
    // bounded: as those of a `ClosureStore`.
    blanks: BTreeMap<Rdf12ExistentialAxiomId, Id>,
}

/// The scratch store with this graph's blank witnesses.
struct ClosureStore {
    store: Store,
    /// What to start from.
    empty: Option<Arc<ClosedEmpty>>,
    // bounded: four standard requirements, one per selected datatype and one per
    // profile region of the finite catalogue.
    blanks: BTreeMap<Rdf12ExistentialAxiomId, Id>,
}
impl ReasoningStore for ClosureStore {
    type Term = Id;
    type Error = io::Error;
    type Snapshot = Snapshot;
    async fn resolve_iri(&mut self, iri: &str) -> io::Result<Id> {
        self.store.resolve_iri(iri).await
    }
    async fn resolve_constant(&mut self, constant: &RuleConstant) -> io::Result<Option<Id>> {
        self.store.resolve_constant(constant).await
    }
    async fn snapshot(&mut self) -> io::Result<Self::Snapshot> {
        self.store.snapshot().await
    }
    async fn contains(&mut self, triple: &[Id; 3]) -> io::Result<bool> {
        self.store.contains(triple).await
    }
    async fn insert_inferred(&mut self, inference: Inference<Id>) -> io::Result<bool> {
        self.store.insert_inferred(inference).await
    }
    async fn stage(&mut self, inference: Inference<Id>) -> io::Result<u64> {
        self.store.stage(inference).await
    }
    async fn settle(&mut self) -> io::Result<u64> {
        self.store.settle().await
    }
    async fn begin_round(&mut self, round: RuleRound<'_, Self::Snapshot>) -> io::Result<bool> {
        self.store.begin_round(round).await
    }
    async fn begin_equality(
        &mut self,
        round: EqualityRound<'_, Self::Snapshot>,
    ) -> io::Result<bool> {
        self.store.begin_equality(round).await
    }
    async fn begin_pairs(&mut self, round: PairRound<'_, Self::Snapshot>) -> io::Result<bool> {
        self.store.begin_pairs(round).await
    }
    async fn next_equal_values(&mut self) -> io::Result<Option<[Id; 2]>> {
        self.store.next_equal_values().await
    }
    async fn begin_lists(
        &mut self,
        round: ListRound<'_, Self::Snapshot>,
    ) -> io::Result<Option<Vec<usize>>> {
        self.store.begin_lists(round).await
    }
    async fn next_step(&mut self) -> io::Result<RoundStep<Id>> {
        self.store.next_step().await
    }
    async fn type_literals(
        &mut self,
        typing: LiteralTyping<'_, Snapshot>,
    ) -> io::Result<Option<u64>> {
        self.store.type_literals(typing).await
    }
    async fn find_subclasses(&mut self, program: &RuleProgram) -> io::Result<bool> {
        self.store.find_subclasses(program).await
    }
    fn found_paths(&mut self) -> bool {
        self.store.found_paths()
    }
    async fn evaluate_queries(&mut self, program: &RuleProgram) -> io::Result<()> {
        self.store.evaluate_queries(program).await
    }
    fn record_conclusions(&mut self, conclusions: Option<Conclusions>) {
        self.store.record_conclusions(conclusions);
    }
    async fn refuse_conclusion(&mut self, triple: &[Id; 3]) -> io::Result<()> {
        self.store.refuse_conclusion(triple).await
    }
    async fn cardinality(&mut self, literal: &Id) -> io::Result<Cardinality> {
        self.store.cardinality(literal).await
    }
    async fn malformed_list(
        &mut self,
        statement: [Id; 3],
        reason: MalformedList,
    ) -> io::Result<()> {
        self.store.malformed_list(statement, reason).await
    }
    async fn find_overturned(
        &mut self,
        check: NegationCheck<'_, Snapshot>,
    ) -> io::Result<Option<OverturnedNegation<Id>>> {
        self.store.find_overturned(check).await
    }
    async fn overturned(&mut self, negation: OverturnedNegation<Id>) -> io::Result<()> {
        self.store.overturned(negation).await
    }
    fn is_cancelled(&self) -> bool {
        self.store.is_cancelled()
    }
}
impl Rdf12WitnessStore for ClosureStore {
    async fn resolve_existential_blank(&mut self, id: Rdf12ExistentialAxiomId) -> io::Result<Id> {
        if let Some(blank) = self.blanks.get(&id) {
            return self.store.graph.representative(*blank).await;
        }
        self.store.work.step()?;
        // Every input label starts with `input`, so these labels are fresh.
        let graph = self.store.graph.name.name().map_or(0, Id::ordinal);
        let label = format!("rdfs{graph}_{}", self.blanks.len());
        let blank = self
            .store
            .storage
            .resolve(EncodedTerm::witness(&label))
            .await?;
        self.blanks.insert(id, blank);
        Ok(blank)
    }
    async fn closed_axioms(&mut self) -> io::Result<Option<Snapshot>> {
        let Some(empty) = &self.empty else {
            return Ok(None);
        };
        self.blanks.clone_from(&empty.blanks);
        self.store.start_from(&empty.base).await.map(Some)
    }
}

#[cfg(test)]
mod tests;
