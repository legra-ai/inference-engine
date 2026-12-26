//! The side of a run that is on a thread of the engine.
use super::{
    delivered::{Decoder, Facts},
    error::{OverturnedRule, RefusedStatement},
    finding::{Finding, FindingDetails, FindingKind, FoundStatement},
    nodes::Nodes,
    received::Encoder,
};
use crate::{
    engine::{
        Evaluation, Limit, Rules, RulesWanted, Settings, ShapesApart, ShapesRefusal,
        delivery::{Delivery, Record},
        failure::EvaluationError,
        finding::FindingPath,
        id::GraphId,
        source::Store,
        store::{Batch, Handle, LoadError, ReportedFinding, ReportedUse, Stated, TermLimits},
        work::Work,
    },
    reasoning::ReasoningError,
    sparql_rl::ExecutableRuleSet,
};
use rdf_structural_model::{GraphName, Quad, Term, Triple};
use std::{error::Error, io, num::NonZeroU32, sync::Arc};
use tokio::{
    runtime::{self, Runtime},
    sync::{mpsc, oneshot},
};

/// What the task of the caller gets.
pub(super) enum Output {
    Facts(Vec<Quad>),
    Finding(Box<Finding>),
    /// There is nothing more.
    End(Ended),
}
pub(super) struct Ended {
    /// Distinct statements that were read.
    pub statements: u64,
    pub result: Result<(), Failure>,
}
/// Why a run did not derive everything.
pub(super) enum Failure {
    Limit(Limit),
    Statement(RefusedStatement),
    Shapes(ShapesRefusal),
    Overturned(Box<OverturnedRule>),
    Storage(io::Error),
    Evaluation(Box<dyn Error + Send + Sync>),
}
impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        match Limit::of_storage(&error) {
            Some(limit) => Self::Limit(limit),
            None => Self::Storage(error),
        }
    }
}
impl From<EvaluationError> for Failure {
    fn from(error: EvaluationError) -> Self {
        if let Some(limit) = error.limit() {
            return Self::Limit(limit);
        }
        match error {
            EvaluationError::Storage(error)
            | EvaluationError::Rules(ReasoningError::Storage(error)) => Self::Storage(error),
            error => Self::Evaluation(error.into()),
        }
    }
}
impl From<LoadError> for Failure {
    fn from(error: LoadError) -> Self {
        let error = match error {
            LoadError::Storage(error) => return error.into(),
            LoadError::Source(error) => error,
        };
        let error = match error.downcast::<RefusedStatement>() {
            Ok(refused) => return Self::Statement(*refused),
            Err(error) => error,
        };
        match error.downcast::<io::Error>() {
            Ok(error) => (*error).into(),
            Err(error) => Self::Evaluation(error),
        }
    }
}

/// The ends of the channels to the task of the caller.
pub(super) struct Channels {
    pub statements: mpsc::Receiver<Vec<Quad>>,
    pub outputs: mpsc::Sender<Output>,
    /// Completes when the caller wants no more.
    pub left: oneshot::Receiver<()>,
}
/// One run.
pub(super) struct Job {
    pub settings: Settings,
    pub rules: Rules,
    /// The rules of the caller, with their names.
    pub labels: Option<ExecutableRuleSet>,
    pub nodes: Arc<Nodes>,
    /// Shapes that are apart from the data, with the blank nodes of the dictionary.
    pub shapes: Option<ShapesApart>,
    /// The rules of a shapes graph that this run takes.
    pub wanted: RulesWanted,
    /// Whether the shapes tell about imports, as no rules do.
    pub with_imports: bool,
}
impl Job {
    /// Run to the end, on the thread of the run.
    pub fn run(self, channels: Channels) {
        let Channels {
            statements,
            outputs,
            left,
        } = channels;
        let terms = self.settings.terms;
        let facts = Facts {
            nodes: self.nodes.clone(),
            output: outputs.clone(),
        };
        let opened = Handle::open(self.settings, || Ok(Arc::new(facts) as Arc<dyn Delivery>));
        let opened = opened.and_then(|storage| {
            let runtime = Self::runtime(storage.workers())?;
            Ok((storage, runtime))
        });
        let (storage, runtime) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                let end = Output::End(Ended {
                    statements: 0,
                    result: Err(error.into()),
                });
                // Without a caller nobody wants to know.
                let _ = outputs.blocking_send(end);
                return;
            }
        };
        let work = Work::new(self.rules.limits.steps.get());
        let shapes = self.shapes;
        let task = Task {
            storage,
            rules: self.rules,
            labels: self.labels,
            decoder: Decoder::new(self.nodes.clone()),
            nodes: self.nodes,
            wanted: self.wanted,
            with_imports: self.with_imports,
            terms,
            outputs: outputs.clone(),
            work: Arc::new(work),
        };
        runtime.block_on(async {
            tokio::select! {
                biased;
                _ = left => {}
                () = Box::pin(task.run(shapes, statements)) => {}
            }
        });
        // This waits for the workers, which then have nothing of the run any more.
        drop(runtime);
        // The caller waits for this one.
        drop(outputs);
    }
    fn runtime(workers: usize) -> io::Result<Runtime> {
        let mut runtime = match workers {
            1 => runtime::Builder::new_current_thread(),
            workers => {
                let mut runtime = runtime::Builder::new_multi_thread();
                runtime.worker_threads(workers);
                runtime
            }
        };
        runtime.enable_time().build()
    }
}

/// A run in the runtime of the engine.
pub(super) struct Task {
    pub(super) storage: Handle,
    rules: Rules,
    labels: Option<ExecutableRuleSet>,
    pub(super) decoder: Decoder,
    nodes: Arc<Nodes>,
    pub(super) wanted: RulesWanted,
    pub(super) with_imports: bool,
    terms: TermLimits,
    outputs: mpsc::Sender<Output>,
    work: Arc<Work>,
}
impl Task {
    async fn run(self, shapes: Option<ShapesApart>, statements: mpsc::Receiver<Vec<Quad>>) {
        let result = self.evaluate(shapes, statements).await;
        let end = Output::End(Ended {
            statements: self.storage.asserted(),
            result,
        });
        // Without a caller nobody wants to know.
        let _ = self.outputs.send(end).await;
    }
    pub(super) async fn send(&self, finding: Finding) -> io::Result<()> {
        let sent = self.outputs.send(Output::Finding(Box::new(finding))).await;
        sent.map_err(|_| io::Error::other("the caller has left"))
    }
    async fn evaluate(
        &self,
        shapes: Option<ShapesApart>,
        statements: mpsc::Receiver<Vec<Quad>>,
    ) -> Result<(), Failure> {
        match &self.rules.program {
            Some(program) => self.storage.name_terms(program.rules.whole()).await?,
            None => self.storage.expect_rules().await,
        }
        self.load(statements).await?;
        let found = self.shacl(shapes).await?;
        let mut rules = self.rules.clone();
        if let Some(program) = found.program {
            rules.program = Some(program);
            rules.validates_program = self.is_check();
        }
        let mut programs = rules.program.iter();
        if programs.any(|program| program.rules.whole().has_negation()) {
            self.storage.hold_back();
        }
        let storage = self.storage.clone();
        let mut evaluation = Evaluation::new(storage, rules, self.work.clone()).await?;
        let mut validation = found.validation;
        while let Some(mut store) = evaluation.next_graph().await? {
            if let Some(validation) = &mut validation {
                evaluation.validate(validation, &mut store).await?;
            }
            self.graph(&mut evaluation, store).await?;
        }
        if let Some(validation) = &mut validation {
            evaluation.validate_implied(validation).await?;
        }
        if let Some(store) = evaluation.implied_graph() {
            self.graph(&mut evaluation, store).await?;
        }
        for unused in found.unused {
            self.send(self.unused(unused)?).await?;
        }
        if let Some(validation) = validation {
            self.shape_results(validation).await?;
        }
        let results = self.storage.finish().await?;
        let mut unused = results.unused();
        while let Some(one) = unused.next().await? {
            self.send(self.without_effect(one)?).await?;
        }
        Ok(())
    }
    /// Store all statements. Those that came together are encoded by one worker.
    async fn load(&self, mut statements: mpsc::Receiver<Vec<Quad>>) -> Result<(), Failure> {
        // bounded: a few parts for each worker.
        let (batches, encoded) = mpsc::channel(self.storage.workers() + 1);
        let encode = async {
            // Without room, wait before the caller is asked for more.
            while let Ok(room) = batches.reserve().await {
                let Some(quads) = statements.recv().await else {
                    break;
                };
                let batch = self.storage.batch();
                let encoding = Encoding {
                    nodes: self.nodes.clone(),
                    limits: self.terms,
                    depth: self.rules.limits.depth,
                };
                room.send(tokio::spawn(async move { encoding.encode(&quads, batch) }));
            }
            drop(batches);
            // After a failure this end of the channel closes, and the source stops.
            drop(statements);
        };
        let (loaded, ()) = tokio::join!(self.storage.load(encoded), encode);
        Ok(loaded?)
    }
    /// Reason over one graph, and deliver its findings.
    async fn graph(&self, evaluation: &mut Evaluation, store: Store) -> Result<(), Failure> {
        let graph = store.graph.name;
        let stated = store.graph.stated();
        let closed = evaluation.close(store).await;
        let failure = match closed {
            Ok(()) => None,
            Err(error) => match self.overturned(evaluation, graph).await? {
                Some(overturned) => return Err(Failure::Overturned(Box::new(overturned))),
                None => Some(Failure::from(error)),
            },
        };
        let deliver = match &failure {
            None => true,
            // Without NOT, a finding is about facts that hold, however the graph goes on.
            Some(Failure::Limit(_)) => !self.storage.holds_back(),
            Some(_) => false,
        };
        if deliver && let Err(error) = self.findings(&stated).await {
            // The first failure is the cause.
            return Err(failure.unwrap_or_else(|| error.into()));
        }
        failure.map_or(Ok(()), Err)
    }
    async fn findings(&self, stated: &Stated) -> io::Result<()> {
        let mut findings = self.storage.new_findings().await?;
        while let Some(finding) = findings.next().await? {
            self.send(self.problem(&finding, stated).await?).await?;
        }
        Ok(())
    }
    pub(super) fn graph_name(&self, text: Option<&str>) -> io::Result<GraphName> {
        text.map_or(Ok(GraphName::Default), |text| self.decoder.graph(text))
    }
    async fn problem(&self, reported: &ReportedFinding, stated: &Stated) -> io::Result<Finding> {
        let finding = &reported.finding;
        let term = |id| self.decoder.term(reported.text(id));
        let path = match finding.path() {
            Some(FindingPath::Term(path)) => Some(self.decoder.iri(reported.text(path))?),
            Some(FindingPath::Type) => Some(self.decoder.iri(FindingPath::TYPE)?),
            None => None,
        };
        let statement = match finding.statement.filter(Record::is_rdf) {
            Some(ids @ [subject, predicate, object]) => Some(FoundStatement {
                triple: Triple::new(
                    self.decoder.subject(reported.text(subject))?,
                    self.decoder.iri(reported.text(predicate))?,
                    term(object)?,
                ),
                is_stated: stated.contains(ids).await?,
            }),
            None => None,
        };
        let details = match finding.datatypes.is_empty() {
            true => FindingDetails::None,
            false => FindingDetails::Datatypes(finding.datatypes),
        };
        Ok(Finding {
            kind: FindingKind::Problem(finding.kind),
            message: finding.kind.sentence(finding.datatypes),
            details,
            focus: term(finding.focus())?,
            path,
            value: finding.value().map(term).transpose()?,
            contradicts: finding.contradicted().map(term).transpose()?,
            statement,
            graph: self.graph_name(finding.graph.name().map(|name| reported.text(name)))?,
        })
    }
    fn without_effect(&self, one: ReportedUse) -> io::Result<Finding> {
        Ok(Finding {
            kind: FindingKind::WithoutEffect,
            message: one.unused.message(),
            focus: self.decoder.term(&one.subject)?,
            path: None,
            value: Some(self.decoder.term(&one.term)?),
            contradicts: None,
            statement: None,
            graph: self.graph_name(one.graph.as_deref())?,
            details: FindingDetails::WithoutEffect {
                statements: one.unused.statements,
                reason: one.unused.into_reason(),
            },
        })
    }
    /// The rule with a `NOT` that ended the run, if one did.
    async fn overturned(
        &self,
        evaluation: &Evaluation,
        graph: GraphId,
    ) -> io::Result<Option<OverturnedRule>> {
        let Some(negation) = self.storage.overturned() else {
            return Ok(None);
        };
        // bounded: the patterns of one `NOT` or `GROUP`.
        let mut facts = Vec::new();
        for fact in negation.facts.iter() {
            let [s, p, o] = *fact;
            facts.push([
                self.term(s).await?,
                self.term(p).await?,
                self.term(o).await?,
            ]);
        }
        let shape_rule = evaluation.names.get(negation.rule).cloned();
        let shape_rule = shape_rule.map(|rule| rule.renamed(|id| self.decoder.named(id)));
        let labels = self.labels.as_ref();
        Ok(Some(OverturnedRule {
            rule: labels.and_then(|rules| rules.rule(negation.rule)).cloned(),
            shape_rule: shape_rule.transpose()?,
            graph: match graph.name() {
                Some(name) => Some(self.term(name).await?),
                None => None,
            },
            part: negation.part,
            facts,
        }))
    }
    async fn term(&self, id: crate::engine::id::Id) -> io::Result<Term> {
        self.decoder.term(&self.storage.text(id).await?)
    }
}

/// What a worker needs to encode statements.
struct Encoding {
    nodes: Arc<Nodes>,
    limits: TermLimits,
    depth: NonZeroU32,
}
impl Encoding {
    /// The statements until the first that cannot be taken.
    fn encode(&self, quads: &[Quad], mut batch: Batch) -> Batch {
        let encoder = Encoder {
            nodes: &self.nodes,
            limits: self.limits,
            depth: self.depth,
        };
        for quad in quads {
            if let Err(error) = encoder.state(quad, &mut batch) {
                batch.fail(error);
                break;
            }
        }
        batch
    }
}
