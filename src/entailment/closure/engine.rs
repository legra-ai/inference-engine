use super::{
    Rdfs12ClosureConfig, Rdfs12ClosureError, Rdfs12ClosureOutcome, Rdfs12ClosureReport,
    constants::ProgramTerms,
    resources::{MappedLiterals, Survey},
};
use crate::{
    entailment::{
        Rdf12SelectedMap,
        rdf::{SelectedReads, Unvalued},
        values::{Isolation, ValueCatalogue, ValueClassifier, ValueResources},
    },
    reasoning::{
        ExecutionProfile, FirstConflict, LayeredProgram, LayeredReasoner, LiteralRole,
        LiteralRuleSelection, LiteralTermAccess, OwlViolation, OwlViolations, Rdf12ContainerAccess,
        Rdf12LiteralPreflight, Rdf12SourceDiagnostic, Rdf12SourceDiagnosticSink, Rdf12WitnessStore,
        Reasoner, ReasoningError, ReasoningStore, RuleBlock, RuleProgram, RuleSelection, Staging,
    },
};
use rdf_reasoning::Rdf12ExistentialAxiomId;
use std::sync::Arc;

/// Materializes the finite RDFS closure of one RDF 1.2 graph.
///
/// The closure holds everything the RDFS semantics entails about the names,
/// blanks and literals of the graph and the RDF and RDFS vocabulary, under the
/// mandatory datatype map and any selected datatypes:
///
/// - the RDF, RDFS and datatype axioms;
/// - the axioms of `rdf:_1` and of each container property in the graph. The
///   closure for every `rdf:_n` is infinite;
/// - one blank witness for each nonempty class the standard requires, and one
///   for each further combination of mapped datatypes with values of its own;
/// - literal typings, by the literal's value, and the typings of every appearing
///   term, terms inside triple terms included;
/// - everything the fourteen RDFS rules and value-space inclusion derive from
///   these. Tuples with a literal or triple term as subject are kept.
///
/// `rdfs14`, that each triple term is a proposition, is not materialized: it
/// would add tuples for each triple term. [`super::Rdfs12PropositionView`]
/// answers it from the stored closure.
///
/// The graph entails a target whose IRIs and literals all occur in the closure
/// exactly when the target matches the closure, under three conditions:
/// [`Rdfs12ClosureReport::confined`] is zero; equal literal values are
/// matched as equal; and no literal is used as a class or property. The standard
/// states the completeness of its closure as a conjecture, so this is an argument
/// and a tested property, not a theorem.
///
/// Clones share the compiled rules, so close many graphs with clones of one value.
#[derive(Clone)]
pub struct Rdfs12Closure {
    pub(super) config: Rdfs12ClosureConfig,
    /// The blocks that the `reasoner` applies in each layer.
    pub(super) rules: RuleSelection,
    /// These blocks alone.
    named: Reasoner,
    pub(super) reasoner: LayeredReasoner,
    /// Further rules and facts, of the caller.
    pub(super) program: Option<LayeredProgram>,
    pub(super) selected: Option<Rdf12SelectedMap>,
}
impl Rdfs12Closure {
    /// Close under the mandatory map: `xsd:string`, `rdf:langString` and
    /// `rdf:dirLangString`.
    #[must_use]
    pub fn new(config: Rdfs12ClosureConfig) -> Self {
        let named = Reasoner::new(ExecutionProfile::RdfsCore, config.structural);
        Self::of(config, ExecutionProfile::RdfsCore.selection(), named)
    }
    fn of(config: Rdfs12ClosureConfig, rules: RuleSelection, named: Reasoner) -> Self {
        Self {
            config,
            rules,
            reasoner: named.clone().into(),
            named,
            program: None,
            selected: None,
        }
    }

    /// Apply further rule blocks together with the RDFS rules, to a common
    /// fixpoint with the rest of the closure. The blocks already in `rdfs-core`
    /// change nothing. [`RuleBlock::OwlRelational`] adds the facts that OWL 2 RL
    /// states to the axioms.
    #[must_use]
    pub fn with_rules(mut self, rules: &RuleSelection) -> Self {
        self.rules = Self::all(rules);
        self.named = Reasoner::for_rules(&self.rules, self.config.structural);
        self.layered()
    }
    /// The same as [`Self::new`] and [`Self::with_rules`], with rules that `prepare` has ready.
    #[cfg(feature = "engine")]
    pub(crate) fn prepared(
        config: Rdfs12ClosureConfig,
        rules: &RuleSelection,
        prepare: impl FnOnce(&RuleSelection) -> Reasoner,
    ) -> Self {
        let rules = Self::all(rules);
        let named = prepare(&rules);
        Self::of(config, rules, named)
    }
    /// These rules together with those of RDFS.
    fn all(rules: &RuleSelection) -> RuleSelection {
        rules.blocks().fold(
            RuleSelection::default().with(RuleBlock::RdfsCore),
            RuleSelection::with,
        )
    }
    /// Apply the rules of a program too, to a common fixpoint with the rest of the closure.
    /// Its facts, such as those of the `DATA` blocks of a rule file, count as facts of
    /// each graph.
    ///
    /// Literals, triple terms and container properties that the program can conclude count
    /// as terms of the graph, even if no rule does so. An ill-typed literal among them
    /// makes the graph inconsistent, like one in the graph. Its diagnostic then has a
    /// triple with the literal that is in neither.
    #[must_use]
    pub fn with_program(self, program: Arc<RuleProgram>) -> Self {
        self.with_layers(program.into())
    }
    /// The same for a program in layers. The other rules go on in each of them.
    pub(crate) fn with_layers(mut self, program: LayeredProgram) -> Self {
        self.program = Some(program);
        self.layered()
    }
    /// Put the named rules and those of the program together.
    fn layered(mut self) -> Self {
        self.reasoner = match &self.program {
            Some(program) => LayeredReasoner::new(&self.named, program),
            None => self.named.clone().into(),
        };
        self
    }
    /// Everything that the program mentions.
    pub(super) fn whole(&self) -> Option<&RuleProgram> {
        self.program.as_ref().map(|program| &**program.whole())
    }
    /// State the facts of the program, as far as they are in its first layer. From here on
    /// they are facts of the graph.
    pub(super) async fn state_facts<S: ReasoningStore>(
        &self,
        store: &mut S,
        report: &mut Rdfs12ClosureReport,
    ) -> Result<(), Rdfs12ClosureError<S::Term, S::Error>> {
        let mut staging = Staging::new(self.config.structural.inferred());
        let first = self.reasoner.first();
        first.state_facts(store, &mut staging).await?;
        report.add(|r| &mut r.inferred, staging.inferred())
    }

    /// Apply a named profile together with the RDFS rules, under a map with its datatypes
    /// and those of `map`.
    ///
    /// [`ExecutionProfile::Owl2Rl`] is every rule of tables 4 to 9 of the
    /// [standard](https://www.w3.org/TR/owl2-profiles/#Reasoning_in_OWL_2_RL_and_RDF_Graphs_using_Rules).
    /// Of these, the store answers which literals have equal values
    /// ([`ReasoningStore::next_equal_values`]), and `dt-diff` is never written: that two
    /// values differ is used only to find contradictions.
    #[must_use]
    pub fn with_profile(self, profile: ExecutionProfile, map: Rdf12SelectedMap) -> Self {
        let datatypes = match profile {
            ExecutionProfile::Owl2Rl => LiteralRuleSelection::owl2_rl(),
            ExecutionProfile::RdfsSubclass | ExecutionProfile::RdfsCore => {
                LiteralRuleSelection::default()
            }
        };
        self.with_rules(&profile.selection())
            .with_selected(map.with(datatypes))
    }
    /// [`ExecutionProfile::Owl2Rl`], if the closure has all its rules and datatypes.
    #[must_use]
    pub fn profile(&self) -> Option<ExecutionProfile> {
        let datatypes = self.selected.map(|map| map.selection()).unwrap_or_default();
        let is_complete = self.rules.includes(&RuleSelection::owl2_rl())
            && datatypes.includes(LiteralRuleSelection::owl2_rl());
        is_complete.then_some(ExecutionProfile::Owl2Rl)
    }

    /// Extend the datatype map. Of the map's value-model bounds only the
    /// inferred-typing cap applies, because the closure checks no value cases.
    #[must_use]
    pub fn with_selected(mut self, selected: Rdf12SelectedMap) -> Self {
        self.selected = (!selected.selection().is_empty()).then_some(selected);
        self
    }

    /// Inspect the source, then stage its closure in `store`.
    ///
    /// `store` must hold exactly the asserted RDF graph and nothing inferred.
    /// Every literal is read before the first write, so an ill-typed literal
    /// leaves the store unchanged, except for the facts of a program. Each tuple goes to the store as soon as it is
    /// derived, and the next one is derived only when that write completes.
    /// No graph-sized relation is held in memory.
    ///
    /// With [`RuleBlock::OwlConsistency`], every match of its rules is recorded, not only
    /// the first one.
    ///
    /// # Errors
    /// Storage, metadata, cancellation or an exhausted budget abort the attempt;
    /// discard the store.
    pub async fn run<S, A, D>(
        &self,
        store: &mut S,
        access: &A,
        sink: &mut D,
    ) -> Result<Rdfs12ClosureOutcome, Rdfs12ClosureError<S::Term, S::Error>>
    where
        S: Rdf12WitnessStore,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>
            + Rdf12ContainerAccess<Term = S::Term, Error = S::Error>,
        D: Rdf12SourceDiagnosticSink<Term = S::Term, Error = S::Error>,
    {
        let config = self.config;
        let mut report = Rdfs12ClosureReport::default();
        let mut reads = self.selected.map(SelectedReads::new);
        self.state_facts(store, &mut report).await?;
        let named = ProgramTerms::of(store, self.whole()).await?;
        let source = store.snapshot().await.map_err(ReasoningError::Storage)?;
        let preflight =
            Rdf12LiteralPreflight::new(config.traversal, config.inspection, LiteralRole::Source);
        let inspected = preflight.run(&source, access, sink).await?;
        report.literals = inspected.literals;
        report.lexical_bytes = inspected.lexical_bytes;
        let mut ill_typed = inspected.diagnostics != 0;
        ill_typed |= preflight.run(&named, access, sink).await?.diagnostics != 0;
        if let Some(reads) = reads.as_mut() {
            let (traversal, limits) = (config.traversal, config.inspection);
            ill_typed |= reads
                .inspect_source(&source, access, sink, traversal, limits)
                .await?;
            ill_typed |= reads
                .inspect_source(&named, access, sink, traversal, limits)
                .await?;
        }
        let mut axioms = None;
        if !ill_typed {
            axioms = self.seed(store, &named, access, &mut report).await?;
            self.type_terms(
                store,
                (&source, &named),
                access,
                reads.as_mut(),
                Unvalued::Refuse,
                &mut report,
            )
            .await?;
        }
        if let Some(reads) = &reads {
            report.add(|r| &mut r.lexical_bytes, reads.report.lexical_bytes)?;
        }
        if ill_typed
            || !self
                .close(store, &source, axioms, access, sink, &mut report)
                .await?
        {
            return Ok(Rdfs12ClosureOutcome::Inconsistent(report));
        }
        Ok(Rdfs12ClosureOutcome::Closed(report))
    }

    /// Run the rules and value-space inclusion to their common fixpoint, then
    /// check the datatype conditions. Returns whether none is violated.
    async fn close<S, A, D>(
        &self,
        store: &mut S,
        source: &S::Snapshot,
        axioms: Option<S::Snapshot>,
        access: &A,
        sink: &mut D,
        report: &mut Rdfs12ClosureReport,
    ) -> Result<bool, Rdfs12ClosureError<S::Term, S::Error>>
    where
        S: Rdf12WitnessStore,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
        D: Rdf12SourceDiagnosticSink<Term = S::Term, Error = S::Error>,
    {
        let (map, limits) = Rdf12SelectedMap::value_map(self.selected);
        let catalogue = ValueCatalogue::resolve(store, map).await?;
        // Every datatype typing of a literal so far follows from its value.
        let typed = store.snapshot().await.map_err(ReasoningError::Storage)?;
        let terms = MappedLiterals { access, map };
        let mut course = self.reasoner.course(axioms);
        let (closure, mut finished) = loop {
            let mut conflicts = FirstConflict(None);
            let run = course.close(store, &mut conflicts);
            let mut finished = match (run.await, conflicts.0) {
                (Err(ReasoningError::Inconsistent), Some(conflict)) => {
                    sink.record(Rdf12SourceDiagnostic::EqualityConflict(conflict))
                        .await
                        .map_err(ReasoningError::Storage)?;
                    return Ok(false);
                }
                (run, _) => run?,
            };
            let run = finished.report;
            report.add(|r| &mut r.inferred, run.inferred)?;
            report.add(|r| &mut r.structural.inferred, run.inferred)?;
            report.add(|r| &mut r.structural.matches, run.matches)?;
            report.structural.rounds = report.structural.rounds.saturating_add(run.rounds);
            let closure = store.snapshot().await.map_err(ReasoningError::Storage)?;
            let mut resources = ValueResources::default();
            let conflict = ValueClassifier {
                closure: &closure,
                catalogue: &catalogue,
                terms: &terms,
                isolation: Isolation::None,
                limits,
            }
            .survey(store, &mut resources)
            .await?;
            if let Some(conflict) = conflict {
                sink.record(conflict.into_diagnostic())
                    .await
                    .map_err(ReasoningError::Storage)?;
                return Ok(false);
            }
            if resources.inferred == 0 {
                if let Some(closure) = course.advance(store, closure, &mut finished).await? {
                    break (closure, finished);
                }
                continue;
            }
            report.add(|r| &mut r.inferred, resources.inferred)?;
            course.go_on_from(closure);
        };
        let survey = Survey {
            source,
            typed: &typed,
            closure: &closure,
            catalogue: &catalogue,
            terms: &terms,
        };
        let violation = match survey.false_literal_typing().await? {
            None => survey.false_inclusion(store).await?,
            violation => violation,
        };
        if let Some(diagnostic) = violation {
            sink.record(diagnostic)
                .await
                .map_err(ReasoningError::Storage)?;
            return Ok(false);
        }
        let examined = finished.report.matches;
        let mut violations = Violations { sink, found: false };
        self.reasoner
            .last()
            .check(store, &mut finished, &mut violations)
            .await?;
        let consistent = !violations.found;
        let examined = finished.report.matches - examined;
        report.add(|r| &mut r.structural.matches, examined)?;
        if !consistent {
            return Ok(false);
        }
        // bounded: one term per witness of the finite catalogue.
        let mut witnesses = Vec::new();
        for id in self.witnesses() {
            let witness = store
                .resolve_existential_blank(id)
                .await
                .map_err(ReasoningError::Storage)?;
            if id == Rdf12ExistentialAxiomId::Rdfs14a {
                report.propositions = survey.proposition_typings(store, &witness).await?;
            } else {
                witnesses.push(witness);
            }
        }
        report.confined = survey.confined(&witnesses).await?;
        Ok(true)
    }
}
/// Hands violations to the caller's sink, and remembers that there are any.
struct Violations<'a, D> {
    sink: &'a mut D,
    found: bool,
}
impl<S, D> OwlViolations<S> for Violations<'_, D>
where
    S: ReasoningStore,
    D: Rdf12SourceDiagnosticSink<Term = S::Term, Error = S::Error>,
{
    async fn found(
        &mut self,
        _: &mut S,
        violation: OwlViolation<S::Term>,
    ) -> Result<(), ReasoningError<S::Error>> {
        self.found = true;
        let recorded = self
            .sink
            .record(Rdf12SourceDiagnostic::OwlViolation(violation));
        recorded.await.map_err(ReasoningError::Storage)
    }
}
