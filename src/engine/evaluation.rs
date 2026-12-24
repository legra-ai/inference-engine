//! Applies the rules of a run to each graph in turn.
use super::{
    closure::{ClosureNotes, Closures},
    contradictions::{Announce, Contradictions},
    datatypes::Mentions,
    failure::EvaluationError,
    findings::Findings,
    id::GraphId,
    source::Store,
    store::{Graph, Handle},
    work::Work,
};
use crate::reasoning::{Reasoner, RuleProgram, RuleSelection, RunLimits};
use rdf_reasoning::RdfMappedDatatypeSet;
use std::{
    io,
    num::{NonZeroU32, NonZeroU64, NonZeroUsize},
    sync::Arc,
};

/// What to derive, and how much of it.
#[derive(Clone)]
pub(crate) struct Rules {
    pub selection: RuleSelection,
    /// Whether to compute the RDFS closure.
    pub closure: bool,
    /// The rules of the rule files.
    pub program: Option<Program>,
    /// The datatypes whose literals have a value.
    pub datatypes: RdfMappedDatatypeSet,
    /// Whether the output has what holds in every graph.
    pub include_axioms: bool,
    /// A contradiction ends a run with this, which gets a description of it.
    pub strict: Option<&'static dyn Announce>,
    pub limits: Limits,
}
/// The rules of the rule files together.
#[derive(Clone)]
pub(crate) struct Program {
    pub rules: Arc<RuleProgram>,
    /// The datatypes that they mention.
    pub mentions: Mentions,
}
/// How much a run may do.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub rounds: NonZeroU32,
    pub inferred: NonZeroU64,
    pub steps: NonZeroU64,
    pub scratch_bytes: NonZeroU64,
    pub term_bytes: NonZeroUsize,
    /// How deep triple terms nest.
    pub depth: NonZeroU32,
}

enum Plan {
    Rules(Reasoner),
    Closure(Box<Closures>),
}
/// Reasons over the graphs of a loaded store, one by one.
pub(crate) struct Evaluation {
    storage: Handle,
    work: Arc<Work>,
    plan: Plan,
    strict: Option<&'static dyn Announce>,
    /// Whether a run without input has facts all the same.
    has_facts_of_its_own: bool,
    graphs: u64,
    after: Option<GraphId>,
}
impl Evaluation {
    /// Prepare to reason over what the store has. Everything is loaded.
    pub async fn new(
        storage: Handle,
        rules: Rules,
        work: Arc<Work>,
    ) -> Result<Self, EvaluationError> {
        storage.settle_equality(&rules.selection).await?;
        let mut evaluation = Self {
            plan: Plan::new(&rules, &storage),
            strict: rules.strict,
            has_facts_of_its_own: rules.include_axioms || rules.program.is_some(),
            graphs: 0,
            after: None,
            storage,
            work,
        };
        let hides_axioms = rules.closure && !rules.include_axioms;
        let program = rules.program;
        if hides_axioms && (program.is_some() || !evaluation.storage.is_empty().await) {
            // Learn what holds in every graph, to tell it from facts about the input.
            let mentioned = program.map(|program| program.mentions);
            let mentions = evaluation.storage.mentions().await;
            let empty = mentions.with(mentioned.unwrap_or_default());
            let store = evaluation.store(evaluation.storage.axioms(empty));
            evaluation.run(store).await?;
        }
        Ok(evaluation)
    }
    fn store(&self, graph: Graph) -> Store {
        Store::new(self.storage.clone(), graph, self.work.clone())
    }
    /// The next graph of the input, which nothing is derived from yet.
    pub async fn next_graph(&mut self) -> io::Result<Option<Store>> {
        let graph = self.storage.next_graph(self.after).await?;
        Ok(graph.map(|graph| {
            self.after = Some(graph.name);
            self.store(graph)
        }))
    }
    /// Derive everything that follows from a graph, and check it.
    pub async fn close(&mut self, store: Store) -> Result<(), EvaluationError> {
        self.run(store).await?;
        self.graphs += 1;
        Ok(())
    }
    /// An input without graphs is one empty default graph, with a nonempty closure, or with
    /// the facts that rules state. This is that graph, if it was so.
    pub fn implied_graph(&self) -> Option<Store> {
        let is_implied = self.graphs == 0 && self.has_facts_of_its_own;
        is_implied.then(|| self.store(self.storage.empty_graph()))
    }
    /// What the closure left out, if there was one.
    pub const fn closure_notes(&self) -> Option<ClosureNotes> {
        match &self.plan {
            Plan::Rules(_) => None,
            Plan::Closure(closures) => Some(closures.notes()),
        }
    }
    /// One graph. The future of a whole run is large, and without a box each caller has
    /// room for it on its stack.
    async fn run(&mut self, mut store: Store) -> Result<(), EvaluationError> {
        if store.graph.is_output() {
            store.graph.open_triple_terms().await?;
        }
        match &mut self.plan {
            Plan::Rules(reasoner) => Box::pin(Self::apply(reasoner, self.strict, store)).await,
            Plan::Closure(closures) => Box::pin(closures.run(store)).await,
        }
    }
    async fn apply(
        reasoner: &Reasoner,
        strict: Option<&'static dyn Announce>,
        mut store: Store,
    ) -> Result<(), EvaluationError> {
        let (storage, graph) = (store.storage.clone(), store.graph.name);
        if let Some(announce) = strict {
            let mut conflicts = Contradictions::new(storage, graph, announce);
            let mut closed = reasoner.extend(&mut store, None, &mut conflicts).await?;
            reasoner
                .check(&mut store, &mut closed, &mut conflicts)
                .await?;
            if conflicts.finish().await? {
                return Err(EvaluationError::Inconsistent {
                    graph: conflicts.words().graph(graph).await?,
                    is_described: true,
                });
            }
        } else {
            let mut conflicts = Findings { storage, graph };
            let mut closed = reasoner.extend(&mut store, None, &mut conflicts).await?;
            reasoner
                .check(&mut store, &mut closed, &mut conflicts)
                .await?;
        }
        store.graph.complete().await?;
        Ok(())
    }
}
impl Plan {
    fn new(rules: &Rules, storage: &Handle) -> Self {
        let selection = &rules.selection;
        let without = (!storage.has_equality()).then(|| selection.without_equality());
        let selection = without.flatten().unwrap_or_else(|| selection.clone());
        if rules.closure {
            return Self::Closure(Box::new(Closures::new(rules, &selection)));
        }
        let limits = rules.limits;
        let limits = RunLimits::new(limits.rounds, limits.inferred, limits.steps);
        let reasoner = Reasoner::for_rules(&selection, limits);
        Self::Rules(match &rules.program {
            Some(program) => reasoner.with_program(&program.rules),
            None => reasoner,
        })
    }
}
