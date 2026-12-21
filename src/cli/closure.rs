//! The complete RDFS closure of each graph, over the command's scratch storage.
use super::{
    args::Args,
    datatypes::Mentions,
    findings::Findings,
    id::{GraphId, Id},
    printer::Printer,
    profile::IgnoredDatatype,
    source::Store,
    store::EncodedTerm,
    terms::Terms,
};
use crate::{
    entailment::{
        NumericValueLimits, PropositionTypings, Rdf12SelectedMap, Rdfs12Closure,
        Rdfs12ClosureConfig, Rdfs12ClosureError, Rdfs12ClosureOutcome, ValueModelLimits,
    },
    reasoning::{
        Inference, LiteralTypingLimits, OccurrenceLimits, Rdf12WitnessStore, ReasoningStore,
        RoundStep, RuleRound, RunLimits, SourceLiteralLimits,
    },
};
use rdf_reasoning::{Rdf12ExistentialAxiomId, RdfMappedDatatypeSet, RdfSelectedDatatype};
use std::{
    collections::BTreeMap,
    io,
    num::{NonZeroU32, NonZeroU64},
};
use xsd_datatypes::XSD_NUMERIC_INTERPRETATION_MAX_BYTES;

/// Closes graphs one at a time and sums their notes for the final statistics.
pub(super) struct Closures {
    config: Rdfs12ClosureConfig,
    /// Which datatypes to leave out, and the limits of reading the others.
    // bounded: one per command-line argument.
    ignored: Vec<IgnoredDatatype>,
    include_axioms: bool,
    steps: NonZeroU64,
    values: NumericValueLimits,
    models: ValueModelLimits,
    strict: bool,
    confined: u64,
    partial_propositions: bool,
}
impl Closures {
    pub fn new(args: &Args) -> anyhow::Result<Self> {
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
        Ok(Self {
            config,
            ignored: args.ignored_datatypes.clone(),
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
        })
    }

    /// The closure under a map of the recognized datatypes among `mentioned`.
    fn under(&self, mentioned: Mentions) -> Rdfs12Closure {
        let map = Rdf12SelectedMap::new(
            IgnoredDatatype::selection(&self.ignored, mentioned),
            self.values,
            self.steps,
            self.models,
        );
        Rdfs12Closure::new(self.config).with_selected(map)
    }
    /// The map for one graph. Datatypes without consequences for the terms of the
    /// graph are needed for the complete closure only.
    async fn of(&self, store: &Store) -> io::Result<Rdfs12Closure> {
        let mentioned = if self.include_axioms {
            Mentions(RdfMappedDatatypeSet::with_defaults(
                RdfSelectedDatatype::ALL,
            ))
        } else if store.graph == GraphId::EMPTY {
            store.storage.mentions(None).await
        } else {
            store.storage.mentions(Some(store.graph)).await
        };
        Ok(self.under(mentioned.consequential()))
    }

    /// Close one graph and record its findings. A strict run instead prints why no
    /// interpretation satisfies the graph, and fails.
    pub async fn run(&mut self, store: Store) -> anyhow::Result<()> {
        let terms = Terms {
            storage: store.storage.clone(),
            work: store.work.clone(),
        };
        let mut printer = Printer {
            storage: store.storage.clone(),
        };
        let graph = store.graph;
        let closure = self.of(&store).await?;
        let mut store = ClosureStore {
            store,
            blanks: BTreeMap::new(),
        };
        let report = if self.strict {
            let outcome = closure
                .run(&mut store, &terms, &mut printer)
                .await
                .map_err(ClosureFailure)?;
            let Rdfs12ClosureOutcome::Closed(report) = outcome else {
                anyhow::bail!(
                    "{} is inconsistent under the recognized datatypes",
                    printer.graph(graph).await?
                );
            };
            report
        } else {
            let mut findings = Findings {
                storage: store.store.storage.clone(),
                graph,
            };
            let report = closure
                .run_tolerant(&mut store, &terms, &mut findings)
                .await
                .map_err(ClosureFailure)?;
            report.closure
        };
        self.confined = self.confined.saturating_add(report.confined);
        self.partial_propositions |= report.propositions == PropositionTypings::Partial;
        Ok(())
    }

    pub fn print_notes(&self) {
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

/// The command's store with this graph's blank witnesses.
struct ClosureStore {
    store: Store,
    // bounded: four standard requirements, one per selected datatype and one per
    // profile region of the finite catalogue.
    blanks: BTreeMap<Rdf12ExistentialAxiomId, Id>,
}
impl ReasoningStore for ClosureStore {
    type Term = Id;
    type Error = io::Error;
    type Snapshot = <Store as ReasoningStore>::Snapshot;
    async fn resolve_iri(&mut self, iri: &str) -> io::Result<Id> {
        self.store.resolve_iri(iri).await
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
    async fn next_step(&mut self) -> io::Result<RoundStep<Id>> {
        self.store.next_step().await
    }
    fn is_cancelled(&self) -> bool {
        self.store.is_cancelled()
    }
}
impl Rdf12WitnessStore for ClosureStore {
    async fn resolve_existential_blank(&mut self, id: Rdf12ExistentialAxiomId) -> io::Result<Id> {
        if let Some(blank) = self.blanks.get(&id) {
            return Ok(*blank);
        }
        self.store.work.step()?;
        // Every input label starts with `input`, so these labels are fresh.
        let graph = self.store.graph.name().map_or(0, Id::ordinal);
        let label = format!("rdfs{graph}_{}", self.blanks.len());
        let blank = self
            .store
            .storage
            .resolve(EncodedTerm::witness(&label)?)
            .await?;
        self.blanks.insert(id, blank);
        Ok(blank)
    }
}
