//! The side of a run that is in the task of the caller.
use super::{
    error::{EngineError, RunCounts, RunEnd},
    finding::Severity,
    job::{Channels, Ended, Failure, Job, Output},
    report::Report,
    traits::{ResultSink, StatementSource},
};
use crate::{
    engine::{Repeats, thread},
    shacl::Verdict,
};
use rdf_structural_model::{Quad, Subject, Term};
use std::io;
use tokio::sync::{mpsc, oneshot};

/// Exchanges messages with the thread of a run.
pub(super) struct Drive {
    statements: mpsc::Sender<Vec<Quad>>,
    outputs: mpsc::Receiver<Output>,
    /// Dropping this ends the run.
    alive: oneshot::Sender<()>,
}
impl Drive {
    /// Parts of the results that wait for the sink.
    const WAITING: usize = 2;

    pub fn start(job: Job) -> io::Result<Self> {
        let (statements, received) = mpsc::channel(1);
        let (results, outputs) = mpsc::channel(Self::WAITING);
        let (alive, left) = oneshot::channel();
        let channels = Channels {
            statements: received,
            outputs: results,
            left,
        };
        thread::for_run("inference-engine").spawn(move || job.run(channels))?;
        Ok(Self {
            statements,
            outputs,
            alive,
        })
    }
    pub async fn run<S: StatementSource, K: ResultSink>(
        self,
        source: S,
        sink: &mut K,
        report: Option<Report>,
        verdict: Verdict,
    ) -> Result<RunEnd, EngineError<S::Error, K::Error>> {
        let Self {
            statements,
            mut outputs,
            alive,
        } = self;
        let result = match Self::feed(source, statements).await {
            Ok(()) => Self::deliver(&mut outputs, sink, report, verdict).await,
            Err(error) => Err(EngineError::Source(error)),
        };
        // The thread is done, or has to stop. It has the other end until everything that it
        // used is free.
        drop(alive);
        while outputs.recv().await.is_some() {}
        result
    }
    /// Give the engine the statements, until it needs no more.
    async fn feed<S: StatementSource>(
        mut source: S,
        statements: mpsc::Sender<Vec<Quad>>,
    ) -> Result<(), S::Error> {
        let mut part = Part::default();
        // The source is asked only when there is room for what it gives. The channel closes
        // when the engine reaches a limit, also while the source waits.
        let Ok(mut room) = statements.reserve().await else {
            return Ok(());
        };
        loop {
            let next = tokio::select! {
                biased;
                () = statements.closed() => return Ok(()),
                next = source.next() => next?,
            };
            let Some(next) = next else {
                room.send(part.quads);
                return Ok(());
            };
            for quad in next {
                if part.add(quad) {
                    room.send(std::mem::take(&mut part).quads);
                    let Ok(more) = statements.reserve().await else {
                        return Ok(());
                    };
                    room = more;
                }
            }
        }
    }
    async fn deliver<E, K: ResultSink>(
        outputs: &mut mpsc::Receiver<Output>,
        sink: &mut K,
        mut report: Option<Report>,
        mut verdict: Verdict,
    ) -> Result<RunEnd, EngineError<E, K::Error>> {
        let mut counts = RunCounts::default();
        while let Some(output) = outputs.recv().await {
            match output {
                Output::Facts(facts) => {
                    let count = facts.len() as u64;
                    sink.facts(facts).await.map_err(EngineError::Sink)?;
                    counts.facts += count;
                }
                Output::Finding(finding) => {
                    let severity = finding.kind.severity();
                    if let Some(severity) = finding.result_severity() {
                        verdict.add(&severity);
                        counts.disallowed += u64::from(verdict.disallows(&severity));
                    }
                    if let Some(report) = &mut report {
                        let repeats = Repeats::new(finding.times());
                        for _ in 0..repeats.written() {
                            let result = report.add(&finding).map_err(EngineError::Storage)?;
                            sink.facts(result).await.map_err(EngineError::Sink)?;
                        }
                        if let Some(message) = repeats.note() {
                            let note = report.repeated(&finding, message);
                            let note = note.map_err(EngineError::Storage)?;
                            sink.facts(note).await.map_err(EngineError::Sink)?;
                        }
                    }
                    sink.finding(*finding).await.map_err(EngineError::Sink)?;
                    *match severity {
                        Severity::Violation => &mut counts.violations,
                        Severity::Warning => &mut counts.warnings,
                        Severity::Information => &mut counts.information,
                    } += 1;
                }
                Output::End(Ended { statements, result }) => {
                    counts.statements = statements;
                    let is_complete = result.is_ok();
                    let has_end = is_complete || matches!(result, Err(Failure::Limit(_)));
                    if let Some(report) = report.filter(|_| has_end) {
                        let end = report
                            .end(&verdict, is_complete)
                            .map_err(EngineError::Storage)?;
                        sink.facts(end).await.map_err(EngineError::Sink)?;
                    }
                    return match result {
                        Ok(()) => Ok(RunEnd::Complete(counts)),
                        Err(Failure::Limit(limit)) => Ok(RunEnd::Limit(limit, counts)),
                        Err(Failure::Statement(error)) => Err(EngineError::Statement(error)),
                        Err(Failure::Shapes(error)) => Err(EngineError::Shapes(error)),
                        Err(Failure::Storage(error)) => Err(EngineError::Storage(error)),
                        Err(Failure::Evaluation(error)) => Err(EngineError::Evaluation(error)),
                    };
                }
            }
        }
        let error = io::Error::other("the thread of the engine panicked");
        Err(EngineError::Evaluation(error.into()))
    }
}

/// Statements that go to the engine together, however few or many the source gives.
#[derive(Default)]
struct Part {
    // bounded: `ROWS`.
    quads: Vec<Quad>,
    bytes: usize,
}
impl Part {
    const ROWS: usize = 8 * 1024;
    const BYTES: usize = 4 << 20;

    /// Whether the part is full now.
    fn add(&mut self, quad: Quad) -> bool {
        // Other terms than literals are seldom long.
        if let Term::Literal(literal) = quad.triple().object() {
            self.bytes += literal.lexical().len();
        }
        if let Subject::Iri(iri) = quad.triple().subject() {
            self.bytes += iri.as_str().len();
        }
        self.quads.push(quad);
        self.quads.len() >= Self::ROWS || self.bytes >= Self::BYTES
    }
}
