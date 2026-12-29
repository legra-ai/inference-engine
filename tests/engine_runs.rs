//! How a run of the engine as a library ends, and what it does until then.
#![cfg(feature = "cli")]
mod engine_support;
use engine_support::{Batches, Reader};
use inference_engine::{
    engine::{
        Collected, Engine, EngineError, Finding, FindingDetails, FindingKind, Limit,
        RefusedStatement, ResultSink, RuleSet, RunEnd, SameAs, ScratchFiles, Severity,
        StatementSource, Statements,
    },
    sparql_rl::{self, ExecutableRuleSet, ParseOptions, RuleLimits},
};
use rdf_structural_model::Quad;
use std::{
    convert::Infallible,
    fmt::Write,
    num::{NonZeroU32, NonZeroU64, NonZeroUsize},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

const TYPE: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#type>";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const BAD: &str = "<urn:a> <urn:p> \"abc\"^^<http://www.w3.org/2001/XMLSchema#integer> .\n";

fn quads(text: &str) -> Vec<Quad> {
    Reader::new().quads(text)
}
/// A chain of classes, with a quadratic number of inferred facts.
fn chain(length: usize) -> String {
    let mut text = String::new();
    for n in 0..length {
        let next = n + 1;
        writeln!(text, "<urn:c{n}> <{RDFS}subClassOf> <urn:c{next}> .").unwrap();
    }
    text
}
fn rules(text: &str) -> ExecutableRuleSet {
    let text = format!(
        "PREFIX : <urn:>\nPREFIX rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#>\n{text}"
    );
    let limits = RuleLimits::standard();
    let rules = sparql_rl::RuleSet::parse(&text, &ParseOptions::default(), &limits).unwrap();
    rules.check(&limits).unwrap().executable(&limits).unwrap()
}
async fn run(
    engine: &Engine,
    text: &str,
) -> (
    Result<RunEnd, EngineError<Infallible, Infallible>>,
    Collected,
) {
    let mut results = Collected::default();
    let end = engine
        .run(Batches::new(&quads(text), 100), &mut results)
        .await;
    (end, results)
}

#[tokio::test]
async fn every_limit_has_a_name_and_the_problems_until_then() {
    let text = BAD.to_owned() + &chain(60);
    let many = NonZeroU64::new(100).unwrap();
    for (limit, engine) in [
        (Limit::Inferred, Engine::new().max_inferred(many)),
        (Limit::Steps, Engine::new().max_steps(many)),
        (Limit::Rounds, Engine::new().max_rounds(NonZeroU32::MIN)),
    ] {
        let (end, results) = run(&engine, &text).await;
        let end = end.unwrap();
        assert!(
            matches!(end, RunEnd::Limit(found, _) if found == limit),
            "{limit}: {end:?}"
        );
        assert!(!end.is_clean());
        assert_eq!(end.counts().statements, 61);
        assert_eq!(end.counts().facts, results.facts.len() as u64);
        assert_eq!(end.counts().violations, results.findings.len() as u64);
    }
    // The first graph is complete, and the second one reaches the limit.
    let mut text = BAD.to_owned();
    for line in chain(60).lines() {
        writeln!(text, "{} <urn:g> .", line.strip_suffix(" .").unwrap()).unwrap();
    }
    let unused = "<urn:a> <http://www.w3.org/2002/07/owl#hasSelf> <urn:b> .\n";
    let engine = Engine::new().max_inferred(NonZeroU64::new(900).unwrap());
    let (end, results) = run(&engine, &(text + unused)).await;
    assert!(
        matches!(end, Ok(RunEnd::Limit(Limit::Inferred, _))),
        "{end:?}"
    );
    assert_eq!(
        results.findings.len(),
        1,
        "statements without effect are not counted yet"
    );
    assert!(results.findings[0].statement.as_ref().unwrap().is_stated);
}

#[tokio::test]
async fn a_limit_while_reading_ends_the_source() {
    let long = format!("<urn:a> <urn:p> \"{}\" .\n", "x".repeat(200));
    let deep = "<urn:a> <urn:p> <<( <urn:a> <urn:p> <<( <urn:a> <urn:p> <urn:b> )>> )>> .\n";
    let bytes = NonZeroUsize::new(150).unwrap();
    for (limit, engine, statement) in [
        (
            Limit::TermBytes,
            Engine::new().max_term_bytes(bytes),
            &long[..],
        ),
        (Limit::Depth, Engine::new().max_depth(NonZeroU32::MIN), deep),
    ] {
        // This source never ends.
        let statement = quads(statement);
        let source = Statements::new(statement.into_iter().cycle());
        let mut results = Collected::default();
        let end = engine.run(source, &mut results).await.unwrap();
        assert!(
            matches!(end, RunEnd::Limit(found, _) if found == limit),
            "{end:?}"
        );
    }
}

#[tokio::test]
async fn memory_is_a_limit_without_scratch_files() {
    let mut text = String::new();
    // Terms without a pattern, so that nothing makes them much smaller.
    let mut state = 1_u64;
    for n in 0..100_000 {
        let name: String = (0..16)
            .map(|_| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                format!("{:x}", state ^ (state >> 29))
            })
            .collect();
        writeln!(text, "<urn:{name}> <urn:p{}> <urn:o> .", n % 7).unwrap();
    }
    let little = Engine::new().memory(32 << 20).findings_only();
    let (end, _) = run(&little.clone().scratch(ScratchFiles::Forbidden), &text).await;
    assert!(
        matches!(end, Ok(RunEnd::Limit(Limit::Memory, _))),
        "{end:?}"
    );
    let (end, _) = run(&little.clone(), &text).await;
    assert!(end.unwrap().is_clean());
    let bytes = NonZeroU64::new(1 << 20).unwrap();
    let (end, _) = run(&little.max_scratch_bytes(bytes), &text).await;
    assert!(
        matches!(end, Ok(RunEnd::Limit(Limit::Scratch, _))),
        "{end:?}"
    );
    // A small input needs no files.
    let engine = Engine::new().scratch(ScratchFiles::Forbidden);
    assert!(matches!(run(&engine, BAD).await.0, Ok(RunEnd::Complete(_))));
}

/// The rule is used, and then the range of its property makes its `NOT` false.
const LONELY: &str = "RULE { ?x :lonely ?y } WHERE { ?x :p ?y NOT { ?y rdf:type :D } }";

#[tokio::test]
async fn a_rule_with_not_waits_for_the_last_check() {
    let range = format!("<urn:lonely> <{RDFS}range> <urn:D> <urn:g> .\n");
    let good = "<urn:x> <urn:p> <urn:y> .\n";
    let bad = format!("<urn:x> <urn:p> <urn:y> <urn:g> .\n{range}");
    let fact = &quads("<urn:x> <urn:lonely> <urn:y> .\n")[0];
    let sets = [vec![RuleSet::Owl2Rl], vec!["rdfs".parse().unwrap()]];
    for sets in sets {
        for same_as in [SameAs::Linked, SameAs::Expanded] {
            let engine = Engine::new().rule_sets(sets.clone()).same_as(same_as);
            let engine = engine.rules(rules(LONELY));
            let (end, results) = run(&engine, good).await;
            assert!(end.unwrap().is_clean());
            assert!(results.facts.contains(fact));

            let (end, results) = run(&engine, &format!("{good}{BAD}{bad}")).await;
            assert!(matches!(end, Ok(RunEnd::Complete(_))), "{end:?}");
            let is_it = |finding: &&Finding| finding.kind == FindingKind::OverturnedRule;
            let found: Vec<_> = results.findings.iter().filter(is_it).collect();
            assert_eq!((found.len(), results.findings.len()), (1, 2));
            let FindingDetails::OverturnedRule(details) = &found[0].details else {
                panic!("{:?}", found[0]);
            };
            assert_eq!(details.rule.as_ref().unwrap().position.line(), 3);
            let expected = ["<urn:y>", TYPE, "<urn:D>"].map(|text| Reader::new().term(text));
            assert_eq!(details.facts, std::slice::from_ref(&expected));
            assert_eq!(found[0].focus, expected[0]);
            assert_eq!(found[0].value.as_ref(), Some(&expected[2]));
            assert_eq!(found[0].kind.severity(), Severity::Violation);
            // The other graph has the conclusions of the rule. This one has those of the named
            // rules, as if there was no other rule.
            assert!(results.facts.contains(fact));
            let named = Engine::new().rule_sets(sets.clone()).same_as(same_as);
            let (_, without) = run(&named, &format!("{good}{BAD}{bad}")).await;
            let of_graph = |results: &Collected| {
                let name = found[0].graph.clone();
                let facts = results
                    .facts
                    .iter()
                    .filter(move |quad| *quad.graph() == name);
                let mut facts: Vec<_> = facts.map(|quad| format!("{quad:?}")).collect();
                facts.sort_unstable();
                facts
            };
            assert_eq!(of_graph(&results), of_graph(&without));

            // A limit leaves nothing of a graph that is not checked.
            let engine = engine.max_inferred(NonZeroU64::new(100).unwrap());
            let (end, results) = run(&engine, &format!("{good}{BAD}{}", chain(60))).await;
            assert!(
                matches!(end, Ok(RunEnd::Limit(Limit::Inferred, _))),
                "{end:?}"
            );
            assert!(results.facts.is_empty() && results.findings.is_empty());
        }
    }
}

#[tokio::test]
async fn rules_run_alone_and_a_bad_literal_in_one_is_refused() {
    let engine = Engine::new().rule_sets([]).rules(rules(LONELY));
    let (end, results) = run(&engine, "<urn:x> <urn:p> <urn:y> .\n").await;
    assert_eq!(end.unwrap().counts().facts, 1);
    assert_eq!(results.facts, quads("<urn:x> <urn:lonely> <urn:y> .\n"));
    // There is no blank node of the source in it, so the engine makes one.
    let engine = Engine::new()
        .rule_sets([])
        .rules(rules("DATA { _:b :p 1 }"));
    let (_, results) = run(&engine, "").await;
    let mut again = Collected::default();
    let end = engine.run(Statements::new(results.facts), &mut again).await;
    let refused = RefusedStatement::OwnScope("urn:inference-engine:nodes".into());
    assert!(matches!(end, Err(EngineError::Statement(found)) if found == refused));

    let bad = rules("DATA { :a :p \"x\"^^<http://www.w3.org/2001/XMLSchema#integer> }");
    let (end, _) = run(&Engine::new().rules(bad), "").await;
    let Err(EngineError::Rule(rule)) = end else {
        panic!("{end:?}");
    };
    assert!(
        rule.rule.is_none() && rule.literal.starts_with("\"x\""),
        "{rule}"
    );
}

#[tokio::test]
async fn blank_nodes_keep_their_scopes_and_labels() {
    use rdf_structural_model::{BlankNodeId, GraphName, Subject, Term, Triple};
    let iri = |text: &str| iri_rfc3987::Iri::<String>::from(iri_rfc3987::Iri::parse(text).unwrap());
    let node = |scope: &str, label: &str| BlankNodeId::try_new(iri(scope), label.into()).unwrap();
    let nodes = [
        node("urn:1", "x"),
        node("urn:2", "x"),
        node("urn:1", "_-7"),
        node("urn:1", "_-d_-7"),
        node("urn:2", "_-7"),
        node("urn:1", "implied0_7"),
        node("urn:1", "a.b"),
        node("urn:1", "é"),
    ];
    let of_class = |node: &BlankNodeId, class: &str| {
        let subject = Subject::BlankNode(node.clone());
        let kind = iri(TYPE.trim_matches(['<', '>']));
        let triple = Triple::new(subject, kind, Term::Iri(iri(class)));
        Quad::new(triple, GraphName::BlankNode(nodes[1].clone()))
    };
    let mut statements: Vec<_> = nodes.iter().map(|node| of_class(node, "urn:A")).collect();
    let subclass = iri(&format!("{RDFS}subClassOf"));
    let schema = Triple::new(
        Subject::Iri(iri("urn:A")),
        subclass,
        Term::Iri(iri("urn:B")),
    );
    statements.push(Quad::new(schema, GraphName::BlankNode(nodes[1].clone())));
    let mut results = Collected::default();
    let end = Engine::new()
        .run(Statements::new(statements), &mut results)
        .await;
    assert!(end.unwrap().is_clean());
    for node in &nodes {
        let fact = of_class(node, "urn:B");
        assert_eq!(
            results.facts.iter().filter(|found| **found == fact).count(),
            1,
            "{node:?}"
        );
    }
    for label in ["a b", "x> <urn:y", ".", "a.", "[]", "[]7", "a\n"] {
        let statement = of_class(&node("urn:1", label), "urn:A");
        let mut results = Collected::default();
        let end = Engine::new()
            .run(Statements::new([statement]), &mut results)
            .await;
        let refused = RefusedStatement::BlankNodeLabel(label.into());
        assert!(
            matches!(end, Err(EngineError::Statement(found)) if found == refused),
            "{label}"
        );
    }
}

#[derive(Debug)]
struct Broken;
impl std::fmt::Display for Broken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("broken")
    }
}
impl std::error::Error for Broken {}

/// Fails after some batches, and counts those that were asked for.
struct Source {
    batch: Vec<Quad>,
    left: Option<usize>,
    asked: Arc<AtomicUsize>,
}
impl StatementSource for Source {
    type Error = Broken;
    async fn next(&mut self) -> Result<Option<Vec<Quad>>, Broken> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        if let Some(left) = &mut self.left {
            *left = left.checked_sub(1).ok_or(Broken)?;
        }
        Ok(Some(self.batch.clone()))
    }
}
/// Takes some facts, and then fails or waits without end.
struct Sink {
    left: usize,
    waits: bool,
    taken: Arc<AtomicUsize>,
}
impl ResultSink for Sink {
    type Error = Broken;
    async fn facts(&mut self, _: Vec<Quad>) -> Result<(), Broken> {
        self.taken.fetch_add(1, Ordering::Relaxed);
        if let Some(left) = self.left.checked_sub(1) {
            self.left = left;
            return Ok(());
        }
        if self.waits {
            std::future::pending::<()>().await;
        }
        Err(Broken)
    }
    async fn finding(&mut self, _: Finding) -> Result<(), Broken> {
        Ok(())
    }
}

#[tokio::test]
async fn errors_of_the_source_and_the_sink_come_back() {
    let asked = Arc::new(AtomicUsize::new(0));
    let source = Source {
        batch: quads(&chain(9)),
        left: Some(3),
        asked: asked.clone(),
    };
    let mut results = Collected::default();
    let end = Engine::new().run(source, &mut results).await;
    assert!(matches!(end, Err(EngineError::Source(Broken))));
    assert_eq!(asked.load(Ordering::Relaxed), 4);
    let mut sink = Sink {
        left: 1,
        waits: false,
        taken: Arc::default(),
    };
    let source = Statements::new(quads(&chain(300)));
    let end = Engine::new().run(source, &mut sink).await;
    assert!(matches!(end, Err(EngineError::Sink(Broken))));
}

/// The threads of runs that this process has.
fn threads() -> Option<usize> {
    let tasks = std::fs::read_dir("/proc/self/task").ok()?;
    let names = tasks.map(|task| std::fs::read_to_string(task.unwrap().path().join("comm")));
    // The system keeps the first 15 bytes of a name.
    Some(
        names
            .filter_map(Result::ok)
            .filter(|name| name.starts_with("inference-engin"))
            .count(),
    )
}

/// One thread has the runtime, so a run that blocks it stops the other task too.
#[tokio::test(flavor = "current_thread")]
async fn a_dropped_run_ends_and_other_tasks_go_on() {
    let folder = tempfile::tempdir().unwrap();
    let engine = Engine::new()
        .memory(1)
        .workers(NonZeroUsize::new(2).unwrap());
    let engine = engine.scratch(ScratchFiles::In(folder.path().to_owned()));
    let ticks = Arc::new(AtomicUsize::new(0));
    let clock = tokio::spawn({
        let ticks = ticks.clone();
        async move {
            loop {
                tokio::time::sleep(Duration::from_millis(1)).await;
                ticks.fetch_add(1, Ordering::Relaxed);
            }
        }
    });
    // While reading: the source has no end, and only new terms would fill the store.
    let asked = Arc::new(AtomicUsize::new(0));
    let source = Source {
        batch: quads(&chain(9)),
        left: None,
        asked: asked.clone(),
    };
    let mut results = Collected::default();
    let run = engine.run(source, &mut results);
    assert!(
        tokio::time::timeout(Duration::from_millis(300), run)
            .await
            .is_err()
    );
    assert!(asked.load(Ordering::Relaxed) > 0);
    // While delivering: the sink waits, and gets no second part.
    let taken = Arc::new(AtomicUsize::new(0));
    let mut sink = Sink {
        left: 0,
        waits: true,
        taken: taken.clone(),
    };
    let run = engine.run(Statements::new(quads(&chain(300))), &mut sink);
    assert!(
        tokio::time::timeout(Duration::from_secs(5), run)
            .await
            .is_err()
    );
    assert_eq!(taken.load(Ordering::Relaxed), 1);
    // While deriving: this takes much longer.
    let mut results = Collected::default();
    let run = engine.run(Statements::new(quads(&chain(2_000))), &mut results);
    assert!(
        tokio::time::timeout(Duration::from_millis(500), run)
            .await
            .is_err()
    );

    assert!(ticks.load(Ordering::Relaxed) > 100);
    clock.abort();
    // The thread of a dropped run ends by itself, and takes its files with it.
    let files = || std::fs::read_dir(folder.path()).unwrap().count();
    let ended = async {
        while files() > 0 || threads().is_some_and(|threads| threads > 0) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let ended = tokio::time::timeout(Duration::from_secs(30), ended).await;
    assert!(ended.is_ok(), "{} files, {:?} threads", files(), threads());
}

#[tokio::test]
async fn a_folder_that_does_not_exist_is_an_error() {
    let missing = ScratchFiles::In("/does/not/exist".into());
    let (end, _) = run(&Engine::new().scratch(missing), BAD).await;
    assert!(matches!(end, Err(EngineError::Storage(_))), "{end:?}");
}

#[test]
fn a_run_can_move_between_threads() {
    fn moves(_: impl Send) {}
    let mut results = Collected::default();
    moves(Engine::new().run(Statements::new(Vec::new()), &mut results));
}
