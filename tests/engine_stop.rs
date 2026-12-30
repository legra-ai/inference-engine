//! A round that would take hours ends at the limit of steps, and when the caller goes away.
#![cfg(feature = "cli")]
mod engine_support;
use engine_support::{Batches, Reader};
use inference_engine::{
    engine::{Collected, Engine, EngineError, Finding, Limit, ResultSink, RunEnd},
    shacl::ShapesGraph,
    sparql_rl::{self, ParseOptions, RuleLimits},
};
use rdf_structural_model::{Quad, Subject, Term};
use std::{
    fmt::Write,
    num::{NonZeroU64, NonZeroUsize},
    time::Duration,
};
use tokio::sync::Mutex;

const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const SH: &str = "http://www.w3.org/ns/shacl#";
/// One test looks at the threads of this process, so the others wait for it.
static ALONE: Mutex<()> = Mutex::const_new(());
/// Far more than an end needs, and far less than the round.
const PATIENCE: Duration = Duration::from_secs(120);
/// Each `?a` is compared with each `?b`, and no two have the same value.
const EACH_WITH_EACH: &str = "?a <urn:p> ?x . ?b <urn:q> ?y FILTER (?x = ?y)";

/// Enough for a round of hours.
const THINGS: usize = 20_000;
/// Two properties of this many things each.
fn quads(count: usize) -> Vec<Quad> {
    let mut text = String::new();
    for n in 0..count {
        writeln!(text, "<urn:a{n}> <urn:p> <urn:x{n}> .").unwrap();
        writeln!(text, "<urn:b{n}> <urn:q> <urn:y{n}> .").unwrap();
    }
    Reader::new().quads(&text)
}
/// The rule as joins of the store, after one whose facts come first.
fn joined() -> Engine {
    let long = EACH_WITH_EACH.replace("urn:p", "urn:first");
    let text = format!(
        "RULE {{ ?a <urn:first> ?x }} WHERE {{ ?a <urn:p> ?x }}
         RULE {{ ?a <urn:r> ?b }} WHERE {{ {long} }}"
    );
    let limits = RuleLimits::standard();
    let rules = sparql_rl::RuleSet::parse(&text, &ParseOptions::default(), &limits).unwrap();
    let rules = rules.check(&limits).unwrap().executable(&limits).unwrap();
    Engine::new().rule_sets([]).rules(rules)
}
/// The same as a query that is evaluated, because of its `VALUES`.
fn evaluated() -> Engine {
    let text = format!(
        "<urn:F> <{TYPE}> <{SH}SPARQLRule> .\n\
         <urn:F> <{SH}order> \"-1\"^^<http://www.w3.org/2001/XMLSchema#integer> .\n\
         <urn:F> <{SH}construct> \"CONSTRUCT {{ ?a <urn:first> ?x }} WHERE {{ ?a <urn:p> ?x }}\" .\n\
         <urn:R> <{TYPE}> <{SH}SPARQLRule> .\n\
         <urn:R> <{SH}construct> \"CONSTRUCT {{ ?a <urn:r> ?b }} \
         WHERE {{ VALUES ?v {{ 1 }} {EACH_WITH_EACH} }}\" .\n"
    );
    let mut graph = ShapesGraph::default();
    for quad in Reader::new().quads(&text) {
        let triple = quad.triple();
        let subject = match triple.subject().clone() {
            Subject::Iri(iri) => Term::Iri(iri),
            Subject::BlankNode(node) => Term::BlankNode(node),
            Subject::Extension(never) => match never {},
        };
        let (predicate, object) = (triple.predicate().clone(), triple.object().clone());
        graph.insert(subject, predicate, object).unwrap();
    }
    Engine::new().rule_sets([]).shapes(graph)
}
/// Both of them with one and with several workers, and once with next to no memory.
fn engines() -> Vec<(String, Engine)> {
    let mut engines = Vec::new();
    for (name, engine) in [("joined", joined()), ("evaluated", evaluated())] {
        for (workers, memory) in [(1, None), (4, None), (2, Some(1))] {
            let name = format!("{name}, {workers} workers, memory {memory:?}");
            let engine = engine.clone().workers(NonZeroUsize::new(workers).unwrap());
            let engine = match memory {
                Some(bytes) => engine.memory(bytes),
                None => engine,
            };
            engines.push((name, engine));
        }
    }
    engines
}

/// Has room for the facts of the first rule, and fails when the long round is on its way.
struct Full {
    room: usize,
}
#[derive(Debug)]
struct NoSpace;
impl std::fmt::Display for NoSpace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("no space left")
    }
}
impl std::error::Error for NoSpace {}
impl ResultSink for Full {
    type Error = NoSpace;
    async fn facts(&mut self, facts: Vec<Quad>) -> Result<(), NoSpace> {
        self.room -= facts.len();
        if self.room > 0 {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        Err(NoSpace)
    }
    async fn finding(&mut self, _: Finding) -> Result<(), NoSpace> {
        Ok(())
    }
}

#[tokio::test]
async fn the_limit_of_steps_ends_a_long_round() {
    let _alone = ALONE.lock().await;
    let quads = quads(THINGS);
    for (name, engine) in engines() {
        let engine = engine.max_steps(NonZeroU64::new(1_000_000).unwrap());
        let mut results = Collected::default();
        let run = engine.run(Batches::new(&quads, 1000), &mut results);
        let end = tokio::time::timeout(PATIENCE, run).await;
        let end = end.expect(&name).unwrap();
        assert!(
            matches!(end, RunEnd::Limit(Limit::Steps, _)),
            "{name}: {end:?}"
        );
    }
}
#[tokio::test]
async fn a_run_below_the_limit_is_complete() {
    let _alone = ALONE.lock().await;
    let quads = quads(300);
    for (name, engine) in engines() {
        let engine = engine.max_steps(NonZeroU64::new(1_000_000).unwrap());
        let mut results = Collected::default();
        let end = engine
            .run(Batches::new(&quads, 1000), &mut results)
            .await
            .unwrap();
        assert!(matches!(end, RunEnd::Complete(_)), "{name}: {end:?}");
    }
}
/// The call comes back only when the threads of the run have ended.
#[tokio::test]
async fn a_sink_that_fails_ends_a_long_round() {
    let _alone = ALONE.lock().await;
    let quads = quads(THINGS);
    for (name, engine) in engines() {
        let mut full = Full { room: THINGS };
        let run = engine.run(Batches::new(&quads, 1000), &mut full);
        let end = tokio::time::timeout(PATIENCE, run).await;
        let end = end.expect(&name);
        assert!(matches!(end, Err(EngineError::Sink(NoSpace))), "{name}");
    }
}

/// The threads of runs that this process has.
#[cfg(target_os = "linux")]
fn threads() -> usize {
    let tasks = std::fs::read_dir("/proc/self/task").unwrap();
    // A thread can end meanwhile. The system keeps the first 15 bytes of a name.
    tasks
        .filter_map(|task| std::fs::read_to_string(task.ok()?.path().join("comm")).ok())
        .filter(|name| name.starts_with("inference-engin"))
        .count()
}
/// Takes everything, and says that the first facts are there.
#[cfg(target_os = "linux")]
struct Told(tokio::sync::mpsc::UnboundedSender<()>);
#[cfg(target_os = "linux")]
impl ResultSink for Told {
    type Error = NoSpace;
    async fn facts(&mut self, _: Vec<Quad>) -> Result<(), NoSpace> {
        self.0.send(()).map_err(|_| NoSpace)
    }
    async fn finding(&mut self, _: Finding) -> Result<(), NoSpace> {
        Ok(())
    }
}
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_caller_that_leaves_ends_a_long_round() {
    let _alone = ALONE.lock().await;
    let quads = quads(THINGS);
    for (name, engine) in engines() {
        let (sender, mut first) = tokio::sync::mpsc::unbounded_channel();
        let mut told = Told(sender);
        tokio::select! {
            _ = engine.run(Batches::new(&quads, 1000), &mut told) => panic!("{name}: no long round"),
            _ = async {
                first.recv().await;
                // Now the round is on its way.
                tokio::time::sleep(Duration::from_secs(1)).await;
            } => assert!(threads() > 0, "{name}"),
        }
        let gone = async {
            while threads() > 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(PATIENCE, gone).await.expect(&name);
    }
}
