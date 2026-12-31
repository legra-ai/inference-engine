//! What a run does, and how much it may use.
use super::{
    drive::Drive,
    error::{EngineError, RefusedRule, RefusedStatement, RunEnd},
    job::Job,
    nodes::Nodes,
    received::Encoder,
    report::Report,
    traits::{ResultSink, StatementSource},
};
use crate::{
    engine::{
        Limits, PreparedRules, Program, RuleNames, Rules, RulesWanted, Settings, ShaclRules,
        ShapesApart, ShapesFailure, ShapesOn, ShapesRefusal, ShapesView, ShownTo,
        choice::{Emit, SameAs},
        datatypes::Mentions,
        profile::{self, IgnoredDatatype, LiteralMeaning, RuleSet},
        settings::ScratchFiles,
        store::{TermLimits, validation::Hierarchy},
        unvalued::Unvalued,
    },
    shacl::{DisallowedSeverities, Purpose, Shapes, ShapesGraph, Verdict},
    sparql_rl::ExecutableRuleSet,
};
use iri_rfc3987::Iri;
use rdf_reasoning::{NumericIdentityPolicy, RdfMappedDatatypeSet, RdfSelectedDatatype};
use rdf_structural_model::GraphName;
use std::{
    io,
    num::{NonZeroU32, NonZeroU64, NonZeroUsize},
    sync::Arc,
    time::SystemTime,
};

/// Derives what follows from statements, and finds what is wrong with them.
///
/// It has the rules and the limits of its runs, and can run any number of times, also at the
/// same time. The first run prepares the built-in rules and later ones use them again, so keep
/// one engine for many small graphs. A clone shares them, unless it gets other rule sets.
///
/// Without other choices it does what the command does: all rules of OWL 2 RL, and a check
/// against the SHACL shapes among the statements.
///
/// ```
/// use inference_engine::engine::{Collected, Engine, Statements};
/// use rdf_structural_model::{GraphName, Quad, Subject, Term, Triple};
/// # use iri_rfc3987::Iri;
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let iri = |text| Iri::<String>::from(Iri::parse(text).unwrap());
/// let state = |s, p, o| {
///     let triple = Triple::new(Subject::Iri(iri(s)), iri(p), Term::Iri(iri(o)));
///     Quad::new(triple, GraphName::Default)
/// };
/// const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
/// const SUBCLASS: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";
/// let statements = [
///     state("urn:Cat", SUBCLASS, "urn:Animal"),
///     state("urn:tom", TYPE, "urn:Cat"),
/// ];
///
/// let mut results = Collected::default();
/// let end = Engine::new().run(Statements::new(statements), &mut results).await?;
/// assert!(end.is_clean());
/// assert!(results.facts.contains(&state("urn:tom", TYPE, "urn:Animal")));
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug)]
#[must_use = "an engine does nothing until it runs"]
pub struct Engine {
    // bounded: as many as the caller names.
    sets: Vec<RuleSet>,
    program: Option<ExecutableRuleSet>,
    /// Shapes that are apart from the data.
    shapes: Option<Arc<ShapesGraph>>,
    shapes_on: Option<ShapesOn>,
    // bounded: as many as the caller names.
    ignored: Vec<IgnoredDatatype>,
    numeric_identity: NumericIdentityPolicy,
    same_as: SameAs,
    include_axioms: bool,
    emit: Emit,
    /// The graph of the findings, if they are facts too.
    report: Option<GraphName>,
    disallowed: DisallowedSeverities,
    memory: Option<u64>,
    workers: Option<NonZeroUsize>,
    scratch: ScratchFiles,
    limits: Limits,
    own_scope: Iri<String>,
    prepared: PreparedRules,
}
impl Default for Engine {
    fn default() -> Self {
        const TERM: NonZeroUsize = NonZeroUsize::new(16 << 20).unwrap();
        const DEPTH: NonZeroU32 = NonZeroU32::new(64).unwrap();
        let own_scope = Iri::parse(Self::OWN_SCOPE).expect("the scope is an IRI");
        Self {
            sets: vec![RuleSet::Owl2Rl],
            program: None,
            shapes: None,
            shapes_on: None,
            ignored: Vec::new(),
            numeric_identity: NumericIdentityPolicy::XsdValueSpaces,
            same_as: SameAs::Linked,
            include_axioms: false,
            emit: Emit::Inferred,
            report: None,
            disallowed: DisallowedSeverities::default(),
            memory: None,
            workers: None,
            scratch: ScratchFiles::System,
            limits: Limits {
                rounds: NonZeroU32::MAX,
                inferred: NonZeroU64::MAX,
                steps: NonZeroU64::MAX,
                scratch_bytes: NonZeroU64::MAX,
                term_bytes: TERM,
                depth: DEPTH,
            },
            own_scope: own_scope.into(),
            prepared: PreparedRules::default(),
        }
    }
}
/// What a run derives.
impl Engine {
    const OWN_SCOPE: &str = "urn:inference-engine:nodes";

    /// All rules of OWL 2 RL, and the limits of the machine.
    pub fn new() -> Self {
        Self::default()
    }
    /// Use these rule sets instead of OWL 2 RL. There can be none, for a run with only
    /// [`Self::rules`].
    pub fn rule_sets(mut self, sets: impl IntoIterator<Item = RuleSet>) -> Self {
        self.sets = sets.into_iter().collect();
        // The engine that this one was cloned from keeps its own.
        self.prepared = PreparedRules::default();
        self
    }
    /// Use rules of your own too. For the rules of several texts, see
    /// [`RuleSet::union`](crate::sparql_rl::RuleSet::union).
    pub fn rules(mut self, rules: ExecutableRuleSet) -> Self {
        self.program = Some(rules);
        self
    }
    /// Check the data against these SHACL shapes. Shapes among the statements are then only
    /// data; without this they are what the data is checked against.
    ///
    /// Shapes see what is stated, and not what is derived, unless [`Self::shapes_on`] or
    /// `sh:entailment` says otherwise. Nothing is loaded for `owl:imports`:
    /// add the statements of imported shapes yourself. A blank node is the same here and in the
    /// data if it has the same scope and label.
    ///
    /// SHACL rules of the shapes graph run together with the rules of the engine. With
    /// [`Self::findings_only`] they do only if `sh:entailment` asks for them, and the shapes
    /// then see what they infer.
    pub fn shapes(mut self, shapes: ShapesGraph) -> Self {
        self.shapes = Some(Arc::new(shapes));
        self
    }
    /// Which statements shapes are checked against. By default it is what is stated, or what
    /// `sh:entailment` of the shapes graph asks for.
    pub const fn shapes_on(mut self, statements: ShapesOn) -> Self {
        self.shapes_on = Some(statements);
        self
    }
    /// Do not interpret the literals of these datatypes.
    pub fn ignore_datatypes(
        mut self,
        datatypes: impl IntoIterator<Item = RdfSelectedDatatype>,
    ) -> Self {
        let ignored = datatypes.into_iter().map(IgnoredDatatype::One);
        self.ignored = ignored.collect();
        self
    }
    /// When two numbers are the same.
    pub const fn numeric_identity(mut self, policy: NumericIdentityPolicy) -> Self {
        self.numeric_identity = policy;
        self
    }
    /// How the facts have terms that are equal.
    pub const fn same_as(mut self, same_as: SameAs) -> Self {
        self.same_as = same_as;
        self
    }
    /// Deliver the facts too that hold in every graph.
    pub const fn include_axioms(mut self) -> Self {
        self.include_axioms = true;
        self
    }
    /// Deliver no facts. This takes less time. Shapes among the statements that cannot be used
    /// are then an error.
    pub const fn findings_only(mut self) -> Self {
        self.emit = Emit::Nothing;
        self
    }
    /// The severities of results that make `sh:conforms` false, for the report and for
    /// [`RunEnd::conforms`]. The default is that of SHACL 1.2: violations, warnings and
    /// information, but not `sh:Debug`, `sh:Trace` and severities that only the shapes graph
    /// knows. With [`DisallowedSeverities::every`] any result counts, as in SHACL 1.0.
    ///
    /// The set is also what decides whether a node conforms to a shape that another shape or
    /// the condition of a SHACL rule refers to. A report has it, unless it is the default.
    pub fn conformance_disallows(mut self, severities: impl Into<DisallowedSeverities>) -> Self {
        self.disallowed = severities.into();
        self
    }
    /// Give the findings to [`ResultSink::facts`] as well, as a SHACL validation report in this
    /// graph. It is the report that the command writes, and it is also there if nothing was
    /// found.
    ///
    /// Results of shapes, and problems that the rules find, are results of the report. Findings
    /// of the kinds [`FindingKind::WithoutEffect`] and [`FindingKind::EndlessRules`] are notes
    /// about the check: no results, so that they do not count for `sh:conforms`. A result is there as often as SHACL counts it,
    /// up to 1,000 times; then a note says how often that is: [`ShapeDetails::times`]. For
    /// the results of shapes and nothing else, use no rule set that checks something: see
    /// [`Self::rule_sets`].
    ///
    /// [`FindingKind::WithoutEffect`]: super::FindingKind::WithoutEffect
    /// [`FindingKind::EndlessRules`]: super::FindingKind::EndlessRules
    /// [`ShapeDetails::times`]: super::ShapeDetails::times
    ///
    /// The rules and shapes of this run do not see the report. A second run with the results
    /// of this one does. The report of a run that ends at a limit has no `sh:conforms`.
    pub fn report_in(mut self, graph: GraphName) -> Self {
        self.report = Some(graph);
        self
    }
    /// The scope of the blank nodes that the engine makes, or that rules state.
    ///
    /// Two runs can give one label to nodes that are not the same, so a run refuses
    /// statements with nodes of its own scope. A program that gives the results of a run to
    /// another one gives each a scope of its own.
    pub fn own_scope(mut self, scope: Iri<String>) -> Self {
        self.own_scope = scope;
        self
    }
}
/// What a run may use.
impl Engine {
    /// Bytes of memory for the engine. Without it they follow from the machine or the
    /// container.
    pub const fn memory(mut self, bytes: u64) -> Self {
        self.memory = Some(bytes);
        self
    }
    /// Threads that reason. Without it they follow from the machine and the memory.
    pub const fn workers(mut self, workers: NonZeroUsize) -> Self {
        self.workers = Some(workers);
        self
    }
    /// Where to put what memory has no room for.
    pub fn scratch(mut self, files: ScratchFiles) -> Self {
        self.scratch = files;
        self
    }
    /// The most bytes of the scratch files together.
    pub const fn max_scratch_bytes(mut self, bytes: NonZeroU64) -> Self {
        self.limits.scratch_bytes = bytes;
        self
    }
    /// The most facts that are inferred, for all graphs together.
    pub const fn max_inferred(mut self, facts: NonZeroU64) -> Self {
        self.limits.inferred = facts;
        self
    }
    /// The most work steps, for all graphs together. That is about one for each row that is
    /// looked at. The number of a run can differ a little with the number of workers, so leave
    /// some room above what a run needs.
    pub const fn max_steps(mut self, steps: NonZeroU64) -> Self {
        self.limits.steps = steps;
        self
    }
    /// The most rounds of the rules in one graph.
    pub const fn max_rounds(mut self, rounds: NonZeroU32) -> Self {
        self.limits.rounds = rounds;
        self
    }
    /// The most bytes of one term, in N-Triples syntax.
    pub const fn max_term_bytes(mut self, bytes: NonZeroUsize) -> Self {
        self.limits.term_bytes = bytes;
        self
    }
    /// How deep triple terms may nest.
    pub const fn max_depth(mut self, levels: NonZeroU32) -> Self {
        self.limits.depth = levels;
        self
    }
}
impl Engine {
    /// Read all statements, reason over each graph, and give the results to the sink.
    ///
    /// Two blank nodes are the same if they have the same scope and label.
    ///
    /// The sink gets nothing before the source is read to its end. Then each graph gives its
    /// facts and its problems, the default graph first; the problems of a graph come in the
    /// order of their kinds. After all graphs come the results of shapes, and then statements
    /// without effect. A run that ends at a limit has none of these. The same
    /// statements in the same order have the same findings, whatever the limits are, if none
    /// is reached.
    ///
    /// The engine has threads of its own. The source and the sink are polled in this future,
    /// in any runtime. Dropping it ends the run: the threads stop at their next step, and the
    /// scratch files are gone.
    ///
    /// # Errors
    /// The source, the sink or the storage failed, or the engine cannot take a statement or a
    /// rule. A limit is no error: see [`RunEnd::Limit`].
    pub async fn run<S: StatementSource, K: ResultSink>(
        &self,
        source: S,
        sink: &mut K,
    ) -> Result<RunEnd, EngineError<S::Error, K::Error>> {
        let job = self.job().map_err(|error| match error {
            NoJob::Rule(rule) => EngineError::Rule(rule),
            NoJob::Shapes(refusal) => EngineError::Shapes(refusal),
            NoJob::Statement(refused) => EngineError::Statement(refused),
            NoJob::Constant(error) => EngineError::Evaluation(error.into()),
        })?;
        let drive = Drive::start(job).map_err(EngineError::Storage)?;
        let report = self.report.clone();
        let report = report.map(|graph| Report::new(graph, self.own_scope.clone()));
        let verdict = Verdict::new(self.disallowed.clone());
        drive.run(source, sink, report, verdict).await
    }
    fn selection(&self) -> profile::Rules {
        let meaning = LiteralMeaning::new(self.numeric_identity, &self.ignored);
        profile::Rules::new(&self.sets, meaning)
    }
    fn terms(&self) -> TermLimits {
        TermLimits::new(self.limits.term_bytes)
    }
    pub(super) fn job(&self) -> Result<Job, NoJob> {
        let rules = self.selection();
        let datatypes = rules.datatypes(&self.ignored);
        let hides_axioms = rules.closure() && !self.include_axioms;
        let program = self.program(&rules, datatypes)?;
        let nodes = Arc::new(Nodes::new(self.own_scope.clone()));
        let wanted = RulesWanted {
            purpose: match self.emit {
                Emit::Nothing => Purpose::Validation,
                Emit::All | Emit::Asserted | Emit::Inferred => Purpose::Inference,
            },
            unvalued: rules
                .closure()
                .then(|| Unvalued::new(datatypes, self.terms())),
            has_others: program.is_some(),
            disallowed: self.disallowed.clone(),
        };
        let shapes = self.known_shapes(&nodes, &wanted)?;
        Ok(Job {
            settings: Settings {
                memory: self.memory,
                workers: self.workers,
                scratch: self.scratch.clone(),
                max_scratch_bytes: self.limits.scratch_bytes.get(),
                max_inferred: self.limits.inferred.get(),
                max_steps: self.limits.steps.get(),
                terms: self.terms(),
                emit: self.emit,
                same_as: rules.equality().then_some(self.same_as),
                numeric_identity: self.numeric_identity,
                datatypes,
                checked: rules.checks().then(|| rules.selection().clone()),
                hides_axioms,
                strict: false,
                now: SystemTime::now(),
            },
            rules: Rules {
                selection: rules.selection().clone(),
                closure: rules.closure(),
                program,
                validates_program: false,
                shown_to: ShownTo::default(),
                datatypes,
                include_axioms: self.include_axioms,
                strict: None,
                limits: self.limits,
                prepared: self.prepared.clone(),
            },
            labels: self.program.clone(),
            nodes,
            shapes,
            wanted,
            view: ShapesView::new(self.shapes_on, &rules, self.emit == Emit::Nothing),
            with_imports: !rules.checks(),
        })
    }
    /// The shapes of the caller, with the blank nodes as the dictionary has them.
    fn known_shapes(
        &self,
        nodes: &Nodes,
        wanted: &RulesWanted,
    ) -> Result<Option<ShapesApart>, NoJob> {
        let Some(graph) = &self.shapes else {
            return Ok(None);
        };
        let refused = |error| NoJob::Shapes(ShapesRefusal::Shape(error));
        // An error has the names of the caller.
        Shapes::read(graph).map_err(refused)?;
        ShaclRules::read(graph, Hierarchy::default(), wanted)?;
        let encoder = Encoder {
            nodes,
            limits: self.terms(),
            depth: self.limits.depth,
        };
        let graph = graph.renamed(|term| encoder.named(term));
        let graph = graph.map_err(|error| match error.downcast::<RefusedStatement>() {
            Ok(refused) => NoJob::Statement(*refused),
            Err(error) => NoJob::Constant(io::Error::other(error)),
        })?;
        Ok(Some(ShapesApart {
            shapes: Arc::new(
                Shapes::read(&graph)
                    .map_err(refused)?
                    .disallowing(self.disallowed.clone()),
            ),
            rules: ShaclRules::read(&graph, Hierarchy::default(), wanted)?,
            unfollowed: Vec::new(),
        }))
    }
    /// The rules of the caller. One that states a literal without a value is refused if the
    /// run checks literals, as it would make a problem of its own in each graph.
    fn program(
        &self,
        rules: &profile::Rules,
        datatypes: RdfMappedDatatypeSet,
    ) -> Result<Option<Program>, NoJob> {
        let Some(executable) = &self.program else {
            return Ok(None);
        };
        let program = executable.program();
        if rules.closure() {
            let unvalued = Unvalued::new(datatypes, self.terms());
            if let Some((rule, literal)) = unvalued.find(program)? {
                return Err(NoJob::Rule(Box::new(RefusedRule {
                    rule: executable.rule(rule).cloned(),
                    literal: literal.to_string(),
                })));
            }
        }
        let mentions = Mentions::of_program(program)?;
        Ok(Some(Program {
            rules: program.clone().into(),
            mentions,
            names: RuleNames::default(),
            checks: Arc::default(),
        }))
    }
}
/// Why the rules cannot run.
pub(super) enum NoJob {
    Rule(Box<RefusedRule>),
    Shapes(ShapesRefusal),
    Statement(RefusedStatement),
    Constant(io::Error),
}
impl From<ShapesFailure> for NoJob {
    fn from(error: ShapesFailure) -> Self {
        match error {
            ShapesFailure::Refused(refusal) => Self::Shapes(refusal),
            ShapesFailure::Storage(error) => Self::Constant(error),
        }
    }
}
impl From<io::Error> for NoJob {
    fn from(error: io::Error) -> Self {
        Self::Constant(error)
    }
}
