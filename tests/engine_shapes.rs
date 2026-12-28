//! The engine as a library checks data against shapes as the command does.
#![cfg(feature = "cli")]
mod engine_support;
use engine_support::{Batches, Reader, Reported, command, written};
use inference_engine::{
    engine::{
        Collected, Engine, EngineError, FindingDetails, FindingKind, RuleSet, RunEnd, Severity,
        ShapesOn, ShapesRefusal,
    },
    shacl::{Entailment, Shapes, ShapesGraph},
};
use rdf_structural_model::{GraphName, Quad, Subject, Term};
use shacl_structural_model::ShaclPath;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    convert::Infallible,
    num::NonZeroUsize,
};

type Ended = Result<RunEnd, EngineError<Infallible, Infallible>>;

const PREFIXES: [(&str, &str); 5] = [
    ("rdf:", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
    ("rdfs:", "http://www.w3.org/2000/01/rdf-schema#"),
    ("sh:", "http://www.w3.org/ns/shacl#"),
    ("xsd:", "http://www.w3.org/2001/XMLSchema#"),
    (":", "urn:"),
];
const SHAPES: &str = r#":S rdf:type sh:NodeShape
:S sh:targetClass :Person
:S sh:property _:name
_:name sh:path :name
_:name sh:minCount "1"^^xsd:integer
_:name sh:message "a name is needed"
:S sh:property _:age
_:age sh:path :age
_:age sh:datatype xsd:integer
_:age sh:severity sh:Warning
:S sh:property _:friend
_:friend sh:path :friend
_:friend sh:class :Person
_:friend sh:severity sh:Info
:S sh:nodeKind sh:IRI
"#;
const DATA: &str = r#":Student rdfs:subClassOf :Person
:a rdf:type :Student
:a :age "old"
:b rdf:type :Person
:b :name "B"
:b :friend _:c
_:c rdf:type :Person
_:c :name "C"
:b :friend :d
"#;

/// Statements with short names as N-Quads.
fn n_quads(text: &str) -> String {
    let word = |word: &str| {
        let (start, word) = match word.rsplit_once("^^") {
            Some((start, datatype)) => (format!("{start}^^"), datatype),
            None => (String::new(), word),
        };
        if word.starts_with(['"', '_']) || !word.contains(':') {
            return format!("{start}{word}");
        }
        let (prefix, iri) = PREFIXES
            .iter()
            .find(|(prefix, _)| word.starts_with(prefix))
            .unwrap();
        format!("{start}<{iri}{}>", &word[prefix.len()..])
    };
    let line = |line: &str| {
        let words: Vec<_> = line.split(' ').map(word).collect();
        words.join(" ") + " .\n"
    };
    text.lines().map(line).collect()
}
fn graph(quads: &[Quad]) -> ShapesGraph {
    let mut graph = ShapesGraph::default();
    for quad in quads {
        let triple = quad.triple();
        let subject = match triple.subject().clone() {
            Subject::Iri(iri) => Term::Iri(iri),
            Subject::BlankNode(node) => Term::BlankNode(node),
            Subject::Extension(never) => match never {},
        };
        graph
            .insert(subject, triple.predicate().clone(), triple.object().clone())
            .unwrap();
    }
    graph
}
fn rdfs() -> Engine {
    Engine::new().rule_sets(["rdfs".parse::<RuleSet>().unwrap()])
}
async fn run(engine: &Engine, quads: &[Quad]) -> (Ended, Collected) {
    let mut results = Collected::default();
    let end = engine.run(Batches::new(quads, 3), &mut results).await;
    (end, results)
}

#[tokio::test]
async fn shapes_of_the_input_find_what_the_command_finds() {
    let directory = tempfile::tempdir().unwrap();
    let imports = ":S sh:shapesGraph :more\n";
    // A blank node of the default graph is no person in the named one.
    let named = ":x rdf:type :Person :g\n:x :age \"1\" :g\n";
    let reader = Reader::new();
    let text = n_quads(&format!("{SHAPES}{DATA}{named}{imports}"));
    std::fs::write(directory.path().join("d.nq"), &text).unwrap();
    let checked = command(directory.path(), &["check", "--rules", "rdfs", "d.nq"]);
    assert_eq!(checked.status.code(), Some(1));
    let expected = Reported::all(&written(&checked), &reader);
    assert!(expected.len() >= 7, "{expected:#?}");
    let quads = reader.quads(&text);
    for engine in [
        rdfs(),
        rdfs().findings_only(),
        rdfs().memory(1).workers(NonZeroUsize::new(3).unwrap()),
    ] {
        let (end, results) = run(&engine, &quads).await;
        let end = end.unwrap();
        assert!(!end.is_clean());
        let found: Vec<_> = results.findings.iter().map(Reported::from).collect();
        assert_eq!(found, expected);
        let count = |severity| {
            let findings = results.findings.iter();
            findings.filter(|f| f.kind.severity() == severity).count() as u64
        };
        let counts = end.counts();
        assert_eq!(counts.violations, count(Severity::Violation));
        assert_eq!(counts.warnings, count(Severity::Warning));
        assert_eq!(counts.information, count(Severity::Information));
        assert!(counts.violations > 0 && counts.warnings > 0 && counts.information > 0);
    }
}

#[tokio::test]
async fn a_finding_has_the_shape_and_what_it_says() {
    let quads = Reader::new().quads(&n_quads(&format!("{SHAPES}{DATA}")));
    let (_, results) = run(&rdfs(), &quads).await;
    let name = results
        .findings
        .iter()
        .find(|finding| finding.message == "a name is needed")
        .unwrap();
    let FindingKind::Shape(constraint) = &name.kind else {
        panic!("{name:?}");
    };
    let min_count = "http://www.w3.org/ns/shacl#MinCountConstraintComponent";
    assert_eq!(constraint.component(), min_count);
    assert_eq!(name.kind.iri(), min_count);
    assert_eq!(name.focus, Reader::new().term("<urn:a>"));
    let property = ShaclPath::Predicate("urn:name".parse().unwrap());
    assert_eq!(name.path, Some(property));
    let FindingDetails::Shape(details) = &name.details else {
        panic!("{name:?}");
    };
    // The label is that of the caller.
    assert_eq!(details.shape, Reader::new().term("_:name"));
    assert_eq!(details.messages.len(), 1);
    assert_eq!(details.times, 1);
    assert_eq!(details.constraint, None);
}

#[tokio::test]
async fn shapes_apart_replace_those_of_the_input() {
    let reader = Reader::new();
    let shapes = graph(&reader.quads(&n_quads(SHAPES)));
    let data = reader.quads(&n_quads(DATA));
    let both = reader.quads(&n_quads(&format!("{SHAPES}{DATA}")));
    let (_, expected) = run(&rdfs(), &both).await;
    let engine = rdfs().shapes(shapes);
    let (end, apart) = run(&engine, &data).await;
    assert!(!end.unwrap().is_clean());
    assert_eq!(apart.findings, expected.findings);
    // The shapes are no facts, and what follows does not depend on them.
    let (_, plain) = run(&rdfs(), &data).await;
    let facts = |results: &Collected| results.facts.iter().cloned().collect::<HashSet<_>>();
    assert_eq!(facts(&apart), facts(&plain));
    assert!(plain.findings.is_empty());

    // Data cannot switch them off, or add some.
    let off = DATA.to_owned()
        + ":S sh:deactivated \"true\"^^xsd:boolean\n:T sh:targetNode :a\n:T sh:nodeKind sh:Literal\n";
    let (_, results) = run(&engine, &reader.quads(&n_quads(&off))).await;
    assert_eq!(results.findings, expected.findings);
    // An engine can run again.
    let (_, again) = run(&engine, &data).await;
    assert_eq!(again.findings, expected.findings);
}

/// A shape can require a node that no statement has.
#[tokio::test]
async fn a_target_node_is_checked_without_data() {
    let reader = Reader::new();
    let shapes = ":S sh:targetNode :a\n:S sh:property _:p\n_:p sh:path :p\n_:p sh:minCount \"1\"^^xsd:integer\n";
    let engine = Engine::new().shapes(graph(&reader.quads(&n_quads(shapes))));
    let (end, results) = run(&engine, &[]).await;
    assert_eq!(end.unwrap().counts().violations, 1);
    assert_eq!(results.findings[0].focus, reader.term("<urn:a>"));
    // The same blank node in the shapes and in the data is one node.
    let shapes = shapes.replace("sh:minCount \"1\"^^xsd:integer", "sh:hasValue _:v");
    let engine = Engine::new().shapes(graph(&reader.quads(&n_quads(&shapes))));
    let data = reader.quads(&n_quads(":a :p _:v\n"));
    let (end, results) = run(&engine, &data).await;
    assert!(end.unwrap().is_clean(), "{:?}", results.findings);
    let data = reader.quads(&n_quads(":a :p _:w\n"));
    let (end, _) = run(&engine, &data).await;
    assert_eq!(end.unwrap().counts().violations, 1);
}

#[tokio::test]
async fn shapes_that_cannot_be_used() {
    let reader = Reader::new();
    let bad = "_:bad sh:targetNode :a\n_:bad sh:minLength \"x\"\n";
    let quads = reader.quads(&n_quads(bad));
    // The run infers, and tells it.
    let (end, results) = run(&rdfs(), &quads).await;
    let end = end.unwrap();
    assert!(!end.is_clean() && end.counts().warnings == 1);
    let [finding] = &results.findings[..] else {
        panic!("{:?}", results.findings);
    };
    assert_eq!(finding.kind, FindingKind::UnusedShapes);
    assert_eq!(finding.focus, reader.term("_:bad"));
    let FindingDetails::UnusedShapes(ShapesRefusal::Shape(refused)) = &finding.details else {
        panic!("{finding:?}");
    };
    let refused = refused.clone();
    // A check, and shapes that the caller gives, need all of them.
    let (end, _) = run(&rdfs().findings_only(), &quads).await;
    let Err(EngineError::Shapes(ShapesRefusal::Shape(error))) = end else {
        panic!("{end:?}");
    };
    assert_eq!(error, refused);
    let (end, _) = run(&rdfs().shapes(graph(&quads)), &[]).await;
    let Err(EngineError::Shapes(ShapesRefusal::Shape(error))) = end else {
        panic!("{end:?}");
    };
    assert_eq!(error, refused);
}

#[tokio::test]
async fn shapes_can_see_what_is_inferred() {
    let reader = Reader::new();
    let data = ":knows rdfs:domain :Student\n:e :knows :b\n";
    let text = n_quads(&format!("{SHAPES}{DATA}{data}"));
    let entailment = "_:g sh:entailment :RDFS";
    let asking = reader.quads(&format!(
        "{text}{}",
        n_quads(entailment).replace("urn:RDFS", "http://www.w3.org/ns/entailment/RDFS")
    ));
    let quads = reader.quads(&text);
    let nameless = |results: &Collected| {
        let findings = results.findings.iter();
        let mut nameless = findings.filter(|finding| finding.message == "a name is needed");
        nameless.any(|finding| finding.focus == reader.term("<urn:e>"))
    };
    let stated = rdfs().shapes_on(ShapesOn::Stated);
    let inferred = rdfs().shapes_on(ShapesOn::Inferred);
    for (engine, quads, is_found) in [
        (rdfs(), &quads, false),
        (stated.clone(), &quads, false),
        (inferred.clone(), &quads, true),
        (rdfs(), &asking, true),
        (inferred, &asking, true),
    ] {
        for engine in [engine.clone().findings_only(), engine] {
            let (end, results) = run(&engine, quads).await;
            assert!(!end.unwrap().is_clean());
            assert_eq!(nameless(&results), is_found);
        }
    }
    let (end, _) = run(&stated.findings_only(), &asking).await;
    let refused = ShapesRefusal::NotSeen(Entailment::Rdfs);
    assert!(matches!(end, Err(EngineError::Shapes(error)) if error == refused));
    let core = Engine::new().rule_sets(["rdfs-core".parse::<RuleSet>().unwrap()]);
    let (end, _) = run(&core.findings_only(), &asking).await;
    let refused = ShapesRefusal::NotInferred(Entailment::Rdfs);
    assert!(matches!(end, Err(EngineError::Shapes(error)) if error == refused));
}

/// A report has the whole path, as the shapes graph has it.
#[tokio::test]
async fn a_path_of_several_steps_is_in_the_finding_and_the_report() {
    let directory = tempfile::tempdir().unwrap();
    let reader = Reader::new();
    let text = n_quads(
        ":S sh:targetNode :a
:S sh:property _:p
_:p sh:minCount \"1\"^^xsd:integer
_:p sh:path _:steps
_:steps rdf:first _:back
_:steps rdf:rest _:last
_:back sh:inversePath :child
_:last rdf:first :name
_:last rdf:rest rdf:nil
:a :p :b",
    );
    std::fs::write(directory.path().join("d.nq"), &text).unwrap();
    let checked = command(directory.path(), &["check", "d.nq"]);
    let command = reader.quads(&written(&checked));
    let name = GraphName::Iri(iri_rfc3987::Iri::parse("urn:report").unwrap().into());
    let engine = Engine::new().report_in(name).findings_only();
    let (_, results) = run(&engine, &reader.quads(&text)).await;
    let step = |name: &str| ShaclPath::Predicate(name.parse().unwrap());
    let path = ShaclPath::Sequence(vec![
        ShaclPath::Inverse(Box::new(step("urn:child"))),
        step("urn:name"),
    ]);
    assert_eq!(results.findings[0].path, Some(path.clone()));
    for report in [command, results.facts] {
        // The result as a shape with this path.
        let mut shape = ShapesGraph::default();
        for quad in &report {
            let triple = quad.triple();
            let name = triple.predicate().as_str();
            let ends = |end: &&str| name.ends_with(end);
            if !["#resultPath", "#inversePath", "#first", "#rest"]
                .iter()
                .any(ends)
            {
                continue;
            }
            let subject = match triple.subject().clone() {
                Subject::Iri(iri) => Term::Iri(iri),
                Subject::BlankNode(node) => Term::BlankNode(node),
                Subject::Extension(never) => match never {},
            };
            if name.ends_with("#resultPath") {
                let kind = reader.term("<http://www.w3.org/ns/shacl#PropertyShape>");
                let rdf_type = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
                let rdf_type = rdf_type.parse().unwrap();
                shape.insert(subject.clone(), rdf_type, kind).unwrap();
            }
            let name = name.replace("#resultPath", "#path").parse().unwrap();
            shape
                .insert(subject, name, triple.object().clone())
                .unwrap();
        }
        let shapes = Shapes::read(&shape).unwrap();
        let paths: Vec<_> = shapes.iter().map(|shape| shape.path().cloned()).collect();
        assert_eq!(paths, [Some(path.clone())]);
    }
}

/// What a report says, node by node, without the names of the nodes.
fn said(report: &[Quad]) -> Vec<BTreeSet<String>> {
    let mut nodes: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for quad in report {
        let triple = quad.triple();
        let predicate = triple.predicate().as_str();
        let object =
            match predicate.ends_with("shacl#result") || predicate.ends_with("quality#note") {
                true => String::new(),
                false => format!("{:?}", triple.object()),
            };
        let about = nodes.entry(format!("{:?}", triple.subject())).or_default();
        about.insert(format!("{predicate} {object}"));
    }
    // The other nodes describe the run.
    let mut all: Vec<_> = nodes
        .into_values()
        .filter(|about| {
            about
                .iter()
                .any(|said| said.contains("/ns/shacl#Validation") || said.contains("quality#Note"))
        })
        .collect();
    all.sort();
    all
}

#[tokio::test]
async fn findings_can_be_facts_too() {
    let directory = tempfile::tempdir().unwrap();
    let reader = Reader::new();
    let bad = ":n :age \"abc\"^^xsd:integer :g\n";
    let text = n_quads(&format!("{SHAPES}{DATA}{bad}"));
    let clean = "<urn:a> <urn:p> <urn:b> .\n";
    let name = GraphName::Iri(iri_rfc3987::Iri::parse("urn:report").unwrap().into());
    for (text, conforms) in [(&text[..], false), (clean, true)] {
        std::fs::write(directory.path().join("d.nq"), text).unwrap();
        let output = command(
            directory.path(),
            &["--emit", "inferred", "--rules", "rdfs", "d.nq"],
        );
        let expected = reader.quads(&written(&output));
        let quads = reader.quads(text);
        let (_, plain) = run(&rdfs(), &quads).await;
        for (engine, has_facts) in [(rdfs(), true), (rdfs().findings_only(), false)] {
            let (end, results) = run(&engine.report_in(name.clone()), &quads).await;
            assert_eq!(results.findings, plain.findings);
            let (report, facts): (Vec<_>, Vec<_>) = results
                .facts
                .into_iter()
                .partition(|quad| *quad.graph() == name);
            assert_eq!(said(&report), said(&expected));
            // The facts are the same, and their number is that of the facts.
            let expected: HashSet<_> = match has_facts {
                true => plain.facts.iter().cloned().collect(),
                false => HashSet::new(),
            };
            assert_eq!(facts.iter().cloned().collect::<HashSet<_>>(), expected);
            let end = end.unwrap();
            assert_eq!(end.counts().facts, facts.len() as u64);
            assert_eq!(end.is_clean(), conforms);
            assert_eq!(end.conforms(), Some(conforms));
            let whole = report.iter().any(|quad| {
                let is_verdict = quad.triple().predicate().as_str().ends_with("#conforms");
                let verdict = format!("\"{conforms}\"^^<http://www.w3.org/2001/XMLSchema#boolean>");
                is_verdict && *quad.triple().object() == reader.term(&verdict)
            });
            assert!(whole, "{report:?}");
        }
    }
}

/// The results of a run are statements for the next one, so its rules can use the findings.
#[tokio::test]
async fn a_second_run_can_reason_over_findings() {
    let reader = Reader::new();
    let quads = reader.quads(&n_quads(&format!("{SHAPES}{DATA}")));
    let (_, first) = run(&rdfs().report_in(GraphName::Default), &quads).await;
    let result = reader.term("<http://www.w3.org/ns/shacl#ValidationResult>");
    let mut found = first.facts;
    let results = found
        .iter()
        .filter(|quad| *quad.triple().object() == result);
    let results = results.count();
    assert_eq!(results, first.findings.len());
    let below = "sh:ValidationResult rdfs:subClassOf :Problem\n";
    found.extend(reader.quads(&n_quads(below)));
    let scope = iri_rfc3987::Iri::parse("urn:second").unwrap();
    let (end, second) = run(&rdfs().own_scope(scope.into()), &found).await;
    assert!(end.unwrap().is_clean());
    let problem = reader.term("<urn:Problem>");
    let problems = second
        .facts
        .iter()
        .filter(|quad| *quad.triple().object() == problem);
    // One more for the class, which is a subclass of itself.
    assert!((results..=results + 2).contains(&problems.count()));
}
