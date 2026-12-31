//! Applies the rules of a run to each graph in turn.
mod drafts;
mod explanation;

use self::drafts::Drafts;
use super::{
    PreparedRules, Seen, ShownTo,
    closure::{ClosureNotes, Closures},
    contradictions::{Announce, Contradictions},
    datatypes::Mentions,
    failure::EvaluationError,
    findings::Findings,
    id::{GraphId, Id},
    source::Store,
    store::{Graph, Handle},
    validation::Validation,
};
use crate::reasoning::{
    EqualityConflicts, LayeredProgram, LayeredReasoner, OverturnedNegation, OwlViolations,
    Reasoner, ReasoningStore, RuleReference, RuleSelection, RunLimits,
};
use crate::shacl::{KnownCheck, ShapeName};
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
    /// The rules of the rule files, or of a shapes graph.
    pub program: Option<Program>,
    /// Whether a validation sees what the program infers, without the other rules.
    pub validates_program: bool,
    /// What sees all that is inferred, and so tells apart the literals that are not equal.
    pub shown_to: ShownTo,
    /// The datatypes whose literals have a value.
    pub datatypes: RdfMappedDatatypeSet,
    /// Whether the output has what holds in every graph.
    pub include_axioms: bool,
    /// A contradiction ends a run with this, which gets a description of it.
    pub strict: Option<&'static dyn Announce>,
    pub limits: Limits,
    /// Where the named rules are ready to run.
    pub prepared: PreparedRules,
}
impl Rules {
    /// What applies these named rules, within the limits of the run.
    pub(super) fn reasoner(&self, selection: &RuleSelection) -> Reasoner {
        self.prepared.reasoner(selection, self.limits.of_rules())
    }
}
/// The rules of the rule files together.
#[derive(Clone)]
pub(crate) struct Program {
    pub rules: LayeredProgram,
    /// The datatypes that they mention.
    pub mentions: Mentions,
    pub names: RuleNames,
    /// What can make a run fail, by number.
    pub checks: Arc<[KnownCheck]>,
}
/// The rules of a shapes graph that the rules of a program are, if one of these has a `NOT`.
#[derive(Clone, Default)]
pub(crate) struct RuleNames(Arc<[ShapeName]>);
impl RuleNames {
    pub fn new(names: Vec<ShapeName>) -> Self {
        Self(names.into())
    }
    pub fn get(&self, rule: RuleReference) -> Option<&ShapeName> {
        match rule {
            RuleReference::Program(index) => self.0.get(index.get()),
            _ => None,
        }
    }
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

impl Limits {
    const fn of_rules(&self) -> RunLimits {
        RunLimits::new(self.rounds, self.inferred, self.steps)
    }
}

/// How much of the program runs with the named rules.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Share {
    All,
    /// One of its parts, on a draft.
    Part(usize),
    Nothing,
}
enum Plan {
    Rules(LayeredReasoner),
    Closure(Box<Closures>),
}
/// Reasons over the graphs of a loaded store, one by one.
pub(crate) struct Evaluation {
    storage: Handle,
    plan: Plan,
    /// Whether later facts can make a conclusion of the program wrong.
    is_revocable: bool,
    /// The named rules alone, for a graph where that happens. The closure has its own.
    without: Option<LayeredReasoner>,
    /// How the program runs if some of its facts are no result.
    drafts: Option<Drafts>,
    /// The program alone, if a validation sees what it infers.
    validated: Option<LayeredReasoner>,
    pub names: RuleNames,
    checks: Arc<[KnownCheck]>,
    strict: Option<&'static dyn Announce>,
    /// Whether a run without input has facts all the same.
    has_facts_of_its_own: bool,
    graphs: u64,
    after: Option<GraphId>,
}
impl Evaluation {
    /// Prepare to reason over what the store has. Everything is loaded.
    pub async fn new(storage: Handle, rules: Rules) -> Result<Self, EvaluationError> {
        storage
            .settle_equality(&rules.selection, rules.shown_to)
            .await?;
        if Plan::is_revocable(&rules) {
            storage.hold_back();
        }
        let names = rules.program.as_ref().map(|program| program.names.clone());
        let checks = rules.program.as_ref().map(|program| program.checks.clone());
        let mut evaluation = Self {
            plan: Plan::new(&rules, &storage),
            validated: Plan::validated(&rules),
            is_revocable: Plan::is_revocable(&rules),
            without: Plan::without(&rules, &storage),
            drafts: Drafts::new(&rules, &Plan::selection(&rules, &storage)),
            names: names.unwrap_or_default(),
            checks: checks.unwrap_or_default(),
            strict: rules.strict,
            has_facts_of_its_own: rules.include_axioms || rules.program.is_some(),
            graphs: 0,
            after: None,
            storage,
        };
        let hides_axioms = rules.closure && !rules.include_axioms;
        let program = rules.program;
        if hides_axioms && (program.is_some() || !evaluation.storage.is_empty().await) {
            // Learn what holds in every graph, to tell it from facts about the input.
            let mentioned = program.map(|program| program.mentions);
            let mentions = evaluation.storage.mentions().await;
            let empty = mentions.with(mentioned.unwrap_or_default());
            let store = evaluation.store(evaluation.storage.axioms(empty));
            evaluation.run(store, Share::All, None).await?;
        }
        Ok(evaluation)
    }
    fn store(&self, graph: Graph) -> Store {
        Store::new(self.storage.clone(), graph)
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
    ///
    /// If a later fact makes a conclusion of the program wrong, the graph gets what follows
    /// without the program, and the result says which rule it was. A strict run fails.
    ///
    /// A validation gets what the graph has in the end, if it wants everything that the run infers.
    pub async fn close(
        &mut self,
        store: Store,
        validation: Option<&mut Validation>,
    ) -> Result<Option<OverturnedNegation<Id>>, EvaluationError> {
        let validation = validation.filter(|one| one.seen() == Seen::Everything);
        match Box::pin(self.derive(store, validation)).await {
            Ok(overturned) => Ok(overturned),
            Err(error) => Err(self.explained(error).await?),
        }
    }
    async fn derive(
        &mut self,
        mut store: Store,
        mut validation: Option<&mut Validation>,
    ) -> Result<Option<OverturnedNegation<Id>>, EvaluationError> {
        self.graphs += 1;
        if Box::pin(self.adopt(&mut store.graph)).await? {
            Box::pin(self.run(store, Share::Nothing, validation)).await?;
            return Ok(None);
        }
        if !self.is_revocable || self.strict.is_some() {
            Box::pin(self.run(store, Share::All, validation)).await?;
            return Ok(None);
        }
        let again = Box::new(self.store(store.graph.again().await?));
        self.storage.start_attempt().await?;
        let result = Box::pin(self.run(store, Share::All, validation.as_deref_mut())).await;
        let overturned = self.storage.take_overturned();
        self.storage.end_attempt(overturned.is_none()).await?;
        if overturned.is_some() {
            Box::pin(self.run(*again, Share::Nothing, validation)).await?;
        } else {
            result?;
        }
        Ok(overturned)
    }
    /// An input without graphs is one empty default graph, with a nonempty closure, or with
    /// the facts that rules state. This is that graph, if it was so.
    pub fn implied_graph(&self) -> Option<Store> {
        let is_implied = self.graphs == 0 && self.has_facts_of_its_own;
        is_implied.then(|| self.store(self.storage.empty_graph()))
    }
    /// Check the statements of a graph that nothing is derived from yet, or what the program
    /// makes of them, if that is what a validation sees.
    pub async fn validate(
        &self,
        validation: &mut Validation,
        store: &mut Store,
    ) -> Result<(), EvaluationError> {
        match Box::pin(self.look_at(validation, store)).await {
            Ok(()) => Ok(()),
            Err(error) => Err(self.explained(error).await?),
        }
    }
    async fn look_at(
        &self,
        validation: &mut Validation,
        store: &mut Store,
    ) -> Result<(), EvaluationError> {
        if validation.seen() == Seen::Everything {
            validation.look(&mut store.graph).await?;
            return Ok(());
        }
        let Some(reasoner) = &self.validated else {
            validation.check(&mut store.graph).await?;
            return Ok(());
        };
        let mut copy = self.store(store.graph.copy().await?);
        if Box::pin(self.adopt_alone(&mut copy.graph)).await? {
            validation.check(&mut copy.graph).await?;
            return Ok(());
        }
        copy.graph.open_triple_terms().await?;
        let (storage, graph) = (store.storage.clone(), store.graph.name);
        let mut conflicts = Findings { storage, graph };
        Box::pin(Self::apply_all(reasoner, &mut copy, &mut conflicts)).await?;
        copy.graph.settle().await?;
        validation.check(&mut copy.graph).await?;
        Ok(())
    }
    /// The same for an input without graphs, if the program infers something from nothing.
    pub async fn validate_implied(
        &self,
        validation: &mut Validation,
    ) -> Result<(), EvaluationError> {
        match self.implied_graph() {
            Some(mut store)
                if self.validated.is_some() && validation.seen() != Seen::Everything =>
            {
                self.validate(validation, &mut store).await
            }
            _ => Ok(()),
        }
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
    async fn run(
        &mut self,
        mut store: Store,
        share: Share,
        validation: Option<&mut Validation>,
    ) -> Result<(), EvaluationError> {
        if store.graph.is_output() && share != Share::Nothing {
            store.graph.open_triple_terms().await?;
        }
        match &mut self.plan {
            Plan::Rules(reasoner) => {
                let without = self.without.as_ref().filter(|_| share == Share::Nothing);
                let reasoner = without.unwrap_or(reasoner);
                Box::pin(Self::apply(reasoner, self.strict, store, validation)).await
            }
            Plan::Closure(closures) => Box::pin(closures.run(store, share, validation)).await,
        }
    }
    async fn apply(
        reasoner: &LayeredReasoner,
        strict: Option<&'static dyn Announce>,
        mut store: Store,
        validation: Option<&mut Validation>,
    ) -> Result<(), EvaluationError> {
        let (storage, graph) = (store.storage.clone(), store.graph.name);
        if let Some(announce) = strict {
            let mut conflicts = Contradictions::new(storage, graph, announce);
            Self::apply_all(reasoner, &mut store, &mut conflicts).await?;
            if conflicts.finish().await? {
                return Err(EvaluationError::Inconsistent {
                    graph: conflicts.words().graph(graph).await?,
                    is_described: true,
                });
            }
        } else {
            let mut conflicts = Findings { storage, graph };
            Self::apply_all(reasoner, &mut store, &mut conflicts).await?;
        }
        if let Some(validation) = validation {
            validation.check_closed(&mut store.graph).await?;
        }
        store.graph.complete().await?;
        Ok(())
    }
    /// Each layer reads what the ones before it concluded. The checks are about the result.
    async fn apply_all<C>(
        reasoner: &LayeredReasoner,
        store: &mut Store,
        conflicts: &mut C,
    ) -> Result<(), EvaluationError>
    where
        C: EqualityConflicts<Store> + OwlViolations<Store>,
    {
        let mut course = reasoner.course(None);
        let mut closed = loop {
            let mut closed = course.close(store, conflicts).await?;
            let view = store.snapshot().await?;
            if course.advance(store, view, &mut closed).await?.is_some() {
                break closed;
            }
        };
        Box::pin(reasoner.last().check(store, &mut closed, conflicts)).await?;
        Ok(())
    }
}
impl Plan {
    /// Whether the program can draw a conclusion that is wrong in the end, as only the named
    /// rules go on after it.
    fn is_revocable(rules: &Rules) -> bool {
        if !rules.closure && rules.selection == RuleSelection::default() {
            return false;
        }
        let mut programs = rules.program.iter();
        // On a draft, the rules run in steps, in which a conclusion stays.
        programs.any(|p| !p.rules.takes_back() && p.rules.whole().has_negation())
    }
    /// The rules that a graph gets without the program, if it can come to that.
    fn without(rules: &Rules, storage: &Handle) -> Option<LayeredReasoner> {
        let mut programs = rules.program.iter();
        let has_drafts = programs.any(|program| program.rules.takes_back());
        if rules.closure || !(has_drafts || Self::is_revocable(rules)) {
            return None;
        }
        let selection = Self::selection(rules, storage);
        Some(rules.reasoner(&selection).into())
    }
    /// The named rules that can do something with the input.
    fn selection(rules: &Rules, storage: &Handle) -> RuleSelection {
        let selection = &rules.selection;
        let without = (!storage.has_equality()).then(|| selection.without_equality());
        without.flatten().unwrap_or_else(|| selection.clone())
    }
    fn validated(rules: &Rules) -> Option<LayeredReasoner> {
        let program = rules.program.as_ref().filter(|_| rules.validates_program)?;
        let none = rules.reasoner(&RuleSelection::default());
        Some(LayeredReasoner::new(&none, &program.rules))
    }
    fn new(rules: &Rules, storage: &Handle) -> Self {
        let selection = Self::selection(rules, storage);
        if rules.closure {
            return Self::Closure(Box::new(Closures::new(rules, &selection)));
        }
        let reasoner = rules.reasoner(&selection);
        Self::Rules(match &rules.program {
            Some(program) => LayeredReasoner::new(&reasoner, &program.rules),
            None => reasoner.into(),
        })
    }
}
