//! What a run does, and how much it may use.
use super::{
    drive::Drive,
    error::{EngineError, RefusedRule, RunEnd},
    job::Job,
    nodes::Nodes,
    traits::{ResultSink, StatementSource},
};
use crate::{
    engine::{
        Limits, Program, Rules, Settings,
        choice::{Emit, SameAs},
        datatypes::Mentions,
        named_term::NamedTerm,
        profile::{self, IgnoredDatatype, LiteralMeaning, RuleSet},
        settings::ScratchFiles,
        store::TermLimits,
        unvalued::Unvalued,
    },
    reasoning::RuleBlock,
    sparql_rl::ExecutableRuleSet,
};
use iri_rfc3987::Iri;
use rdf_reasoning::{NumericIdentityPolicy, RdfMappedDatatypeSet, RdfSelectedDatatype};
use std::{
    io,
    num::{NonZeroU32, NonZeroU64, NonZeroUsize},
    sync::Arc,
};
use xsd_datatypes::XSD_NUMERIC_INTERPRETATION_MAX_BYTES;

/// Derives what follows from statements, and finds what is wrong with them.
///
/// It has the rules and the limits of its runs, and can run any number of times, also at the
/// same time. Without other choices it does what the command does: all rules of OWL 2 RL.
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
    // bounded: as many as the caller names.
    ignored: Vec<IgnoredDatatype>,
    numeric_identity: NumericIdentityPolicy,
    same_as: SameAs,
    include_axioms: bool,
    emit: Emit,
    memory: Option<u64>,
    workers: Option<NonZeroUsize>,
    scratch: ScratchFiles,
    limits: Limits,
    own_scope: Iri<String>,
}
impl Default for Engine {
    fn default() -> Self {
        const TERM: NonZeroUsize = NonZeroUsize::new(16 << 20).unwrap();
        const DEPTH: NonZeroU32 = NonZeroU32::new(64).unwrap();
        let own_scope = Iri::parse(Self::OWN_SCOPE).expect("the scope is an IRI");
        Self {
            sets: vec![RuleSet::Owl2Rl],
            program: None,
            ignored: Vec::new(),
            numeric_identity: NumericIdentityPolicy::XsdValueSpaces,
            same_as: SameAs::Linked,
            include_axioms: false,
            emit: Emit::Inferred,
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
        self
    }
    /// Use rules of your own too. For the rules of several texts, see
    /// [`RuleSet::union`](crate::sparql_rl::RuleSet::union).
    pub fn rules(mut self, rules: ExecutableRuleSet) -> Self {
        self.program = Some(rules);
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
    /// Deliver no facts. This takes less time.
    pub const fn findings_only(mut self) -> Self {
        self.emit = Emit::Nothing;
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
    /// The most work steps, for all graphs together.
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
    /// order of their kinds. Statements without effect come after all graphs. The same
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
            NoJob::Constant(error) => EngineError::Evaluation(error.into()),
        })?;
        let drive = Drive::start(job).map_err(EngineError::Storage)?;
        drive.run(source, sink).await
    }
    fn selection(&self) -> profile::Rules {
        let meaning = LiteralMeaning::new(self.numeric_identity, &self.ignored);
        profile::Rules::new(&self.sets, meaning)
    }
    /// The datatypes whose literals have a value. Only the rules of OWL 2 RL know
    /// `rdf:PlainLiteral`.
    fn datatypes(&self, rules: &profile::Rules) -> RdfMappedDatatypeSet {
        let plain = IgnoredDatatype::One(RdfSelectedDatatype::PlainLiteral);
        let is_known = rules.selection().contains(RuleBlock::OwlRelational);
        let ignored = self.ignored.iter().copied();
        // bounded: as many as the caller names, and one.
        let ignored: Vec<_> = ignored.chain((!is_known).then_some(plain)).collect();
        IgnoredDatatype::recognized(&ignored)
    }
    fn terms(&self) -> TermLimits {
        const MOST_INTERPRETED: NonZeroUsize =
            NonZeroUsize::new(XSD_NUMERIC_INTERPRETATION_MAX_BYTES).unwrap();
        TermLimits {
            text: self.limits.term_bytes.get(),
            value: self.limits.term_bytes.min(MOST_INTERPRETED),
        }
    }
    fn job(&self) -> Result<Job, NoJob> {
        let rules = self.selection();
        let datatypes = self.datatypes(&rules);
        let hides_axioms = rules.closure() && !self.include_axioms;
        let program = self.program(&rules, datatypes)?;
        let holds_back = program.as_ref().is_some_and(|p| p.rules.has_negation());
        Ok(Job {
            settings: Settings {
                memory: self.memory,
                workers: self.workers,
                scratch: self.scratch.clone(),
                max_scratch_bytes: self.limits.scratch_bytes.get(),
                max_inferred: self.limits.inferred.get(),
                terms: self.terms(),
                emit: self.emit,
                holds_back,
                same_as: rules.equality().then_some(self.same_as),
                numeric_identity: self.numeric_identity,
                datatypes,
                checked: rules.checks().then(|| rules.selection().clone()),
                hides_axioms,
                strict: false,
            },
            rules: Rules {
                selection: rules.selection().clone(),
                closure: rules.closure(),
                program,
                datatypes,
                include_axioms: self.include_axioms,
                strict: None,
                limits: self.limits,
            },
            labels: self.program.clone(),
            holds_back,
            nodes: Arc::new(Nodes::new(self.own_scope.clone())),
        })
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
        let mut mentions = Mentions::default();
        for constant in program.constants() {
            mentions = mentions.with(NamedTerm::new(constant)?.mentions());
        }
        Ok(Some(Program {
            rules: program.clone(),
            mentions,
        }))
    }
}
/// Why the rules cannot run.
enum NoJob {
    Rule(Box<RefusedRule>),
    Constant(io::Error),
}
impl From<io::Error> for NoJob {
    fn from(error: io::Error) -> Self {
        Self::Constant(error)
    }
}
