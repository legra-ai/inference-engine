//! The complete RDFS closure of each graph, over the command's scratch storage.
use super::{
    args::Args,
    datatypes::Mentions,
    findings::Findings,
    id::Id,
    printer::Printer,
    profile::IgnoredDatatype,
    rule_files::RuleFiles,
    source::{Snapshot, Store},
    store::{Base, EncodedTerm},
    terms::Terms,
};
use crate::{
    entailment::{
        NumericValueLimits, PropositionTypings, Rdf12SelectedMap, Rdfs12Closure,
        Rdfs12ClosureConfig, Rdfs12ClosureError, Rdfs12ClosureOutcome, ValueModelLimits,
    },
    reasoning::{
        Cardinality, EqualityRound, Inference, ListRound, LiteralTyping, LiteralTypingLimits,
        MalformedList, NegationCheck, OccurrenceLimits, OverturnedNegation, PairRound,
        Rdf12WitnessStore, ReasoningStore, RoundStep, RuleConstant, RuleRound, RuleSelection,
        RunLimits, SourceLiteralLimits,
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

/// Closes graphs one at a time and sums their notes for the final statistics.
pub(super) struct Closures {
    closure: Rdfs12Closure,
    /// The same with the rules of the rule files, for the graphs of the input.
    programmed: Option<Rdfs12Closure>,
    /// The datatypes that the rule files mention.
    mentioned: Mentions,
    /// Which datatypes to leave out, and the limits of reading the others.
    // bounded: one per command-line argument, and one more.
    ignored: Vec<IgnoredDatatype>,
    /// What the run is of OWL 2 RL.
    standard: Option<&'static str>,
    include_axioms: bool,
    steps: NonZeroU64,
    values: NumericValueLimits,
    models: ValueModelLimits,
    strict: bool,
    confined: u64,
    partial_propositions: bool,
    /// Closures of the empty graph that were computed. `None` if the output shows
    /// some of its rows, which then belong to each graph.
    // bounded: some maps.
    empty: Vec<(Mentions, Option<Arc<ClosedEmpty>>)>,
}
impl Closures {
    pub fn new(
        args: &Args,
        rules: &RuleSelection,
        files: Option<&RuleFiles>,
    ) -> anyhow::Result<Self> {
        // `max_steps` also bounds every storage operation of the whole command.
        let (steps, inferred) = (args.max_steps, args.max_inferred);
        let bytes = args.max_scratch_bytes.get();
        let config = Rdfs12ClosureConfig {
            axioms: inferred,
            structural: RunLimits::new(args.max_rounds, inferred, steps),
            // A triple term at the maximum input depth still has components.
            traversal: OccurrenceLimits::new(args.max_depth.saturating_add(1), steps, steps),
            inspection: SourceLiteralLimits::new(steps, NonZeroU64::MAX, bytes),
            literals: LiteralTypingLimits::new(steps, inferred, bytes),
            iri_bytes: NonZeroU32::try_from(args.max_term_bytes).unwrap_or(NonZeroU32::MAX),
        };
        let closure = Rdfs12Closure::new(config).with_rules(rules);
        let programmed = files.map(|files| closure.clone().with_program(files.program.clone()));
        Ok(Self {
            closure,
            programmed,
            mentioned: files.map(|files| files.mentions).unwrap_or_default(),
            ignored: args.uninterpreted(),
            standard: args.rules().standard(),
            include_axioms: args.include_axioms,
            steps,
            values: NumericValueLimits::new(
                args.max_term_bytes
                    .get()
                    .min(XSD_NUMERIC_INTERPRETATION_MAX_BYTES),
                bytes,
            )?,
            // The closure runs no value cases, so only the typing cap applies.
            models: ValueModelLimits::new(
                NonZeroU32::MIN,
                NonZeroU32::MIN,
                NonZeroU64::MIN,
                inferred,
            ),
            strict: args.strict,
            confined: 0,
            partial_propositions: false,
            empty: Vec::new(),
        })
    }

    /// The closure under a map of the recognized datatypes among `mentioned`. What holds in
    /// every graph does not depend on the rule files.
    fn under(&self, mentioned: Mentions, is_output: bool) -> Rdfs12Closure {
        let programmed = self.programmed.as_ref().filter(|_| is_output);
        let map = Rdf12SelectedMap::new(
            IgnoredDatatype::selection(&self.ignored, mentioned),
            self.values,
            self.steps,
            self.models,
        );
        let closure = programmed.unwrap_or(&self.closure);
        closure.clone().with_selected(map)
    }
    /// The datatypes to interpret in one graph. Those without consequences for the
    /// terms of the graph are needed for the complete closure only.
    fn relevant(&self, store: &Store) -> Mentions {
        if self.include_axioms {
            Mentions(RdfMappedDatatypeSet::with_defaults(
                RdfSelectedDatatype::ALL,
            ))
        } else {
            let mentions = store.graph.mentions.with(self.mentioned);
            mentions.consequential()
        }
    }

    /// Close one graph and record its findings. A strict run instead prints why no
    /// interpretation satisfies the graph, and fails.
    pub async fn run(&mut self, store: Store) -> anyhow::Result<()> {
        let mentions = self.relevant(&store);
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
        let mut store = Box::pin(self.close(store, mentions)).await?;
        store.store.graph.complete().await?;
        Ok(())
    }
    /// The closure of the empty graph under a map, which every other one has.
    async fn empty(
        &mut self,
        store: &Store,
        mentions: Mentions,
    ) -> anyhow::Result<Option<Arc<ClosedEmpty>>> {
        /// Graphs of one input mostly mention the same datatypes.
        const KNOWN: usize = 16;
        if let Some((_, known)) = self.empty.iter().find(|(map, _)| *map == mentions) {
            return Ok(known.clone());
        }
        let empty = store.storage.base(mentions);
        let empty = ClosureStore {
            store: Store::new(store.storage.clone(), empty, store.work.clone()),
            blanks: BTreeMap::new(),
            empty: None,
        };
        let ClosureStore { store, blanks, .. } = Box::pin(self.close(empty, mentions)).await?;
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
    ) -> anyhow::Result<ClosureStore> {
        let storage = store.store.storage.clone();
        let graph = store.store.graph.name;
        let terms = Terms {
            storage: storage.clone(),
            work: store.store.work.clone(),
        };
        let closure = self.under(mentions, store.store.graph.is_output());
        let report = if self.strict {
            let mut printer = Printer::new(storage, graph);
            let outcome = Box::pin(closure.run(&mut store, &terms, &mut printer))
                .await
                .map_err(ClosureFailure)?;
            let Rdfs12ClosureOutcome::Closed(report) = outcome else {
                let found = printer.finish().await?;
                let graph = printer.graph(graph).await?;
                if found {
                    anyhow::bail!("{graph} is inconsistent");
                }
                anyhow::bail!("{graph} is inconsistent under the recognized datatypes");
            };
            report
        } else {
            let mut findings = Findings { storage, graph };
            let report = Box::pin(closure.run_tolerant(&mut store, &terms, &mut findings))
                .await
                .map_err(ClosureFailure)?;
            report.closure
        };
        self.confined = self.confined.saturating_add(report.confined);
        self.partial_propositions |= report.propositions == PropositionTypings::Partial;
        Ok(store)
    }

    pub fn print_notes(&self) {
        if let Some(standard) = self.standard {
            eprintln!("{standard}");
        }
        eprintln!(
            "finite RDFS closure; not materialized: axioms of each rdf:_n absent from its graph, \
             triple terms as rdfs:Proposition (rdfs14)"
        );
        if self.confined > 0 {
            eprintln!(
                "{} resources have few possible datatype values; facts that hold only by \
                 checking each value are not included",
                self.confined
            );
        }
        if self.partial_propositions {
            eprintln!("a graph gives triple terms further RDFS consequences, which are omitted");
        }
    }
}

/// Keeps the library error as the source without requiring `Display` on terms.
#[derive(Debug)]
struct ClosureFailure(Rdfs12ClosureError<Id, io::Error>);
impl std::fmt::Display for ClosureFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
impl std::error::Error for ClosureFailure {}

/// The closure of the empty graph under one datatype map.
struct ClosedEmpty {
    base: Base,
    // bounded: as those of a `ClosureStore`.
    blanks: BTreeMap<Rdf12ExistentialAxiomId, Id>,
}

/// The command's store with this graph's blank witnesses.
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
            .resolve(EncodedTerm::witness(&label)?)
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
