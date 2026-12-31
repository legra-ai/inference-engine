//! The engine as a library applies SHACL rules as the command does.
#![cfg(feature = "cli")]
mod engine_support;
use engine_support::{Batches, Reader, command, written};
use inference_engine::{
    engine::{
        Collected, Engine, EngineError, FindingDetails, FindingKind, RuleSet, RunEnd, ShapesRefusal,
    },
    shacl::ShapesGraph,
};
use rdf_structural_model::{Quad, Subject, Term};
use std::{collections::HashSet, convert::Infallible};

const TYPE: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#type>";
const SH: &str = "http://www.w3.org/ns/shacl#";

fn rule(name: &str, query: &str) -> String {
    format!("<urn:{name}> {TYPE} <{SH}SPARQLRule> .\n<urn:{name}> <{SH}construct> \"{query}\" .\n")
}
fn rules() -> String {
    let shape = format!(
        "<urn:S> <{SH}targetClass> <urn:C> .\n<urn:S> <{SH}rule> <urn:One> .\n\
         <urn:Two> <{SH}layer> \"1\"^^<http://www.w3.org/2001/XMLSchema#integer> .\n\
         <urn:S> <{SH}property> _:q .\n_:q <{SH}path> <urn:q> .\n\
         _:q <{SH}minCount> \"1\"^^<http://www.w3.org/2001/XMLSchema#integer> .\n"
    );
    let one = rule("One", "CONSTRUCT { $this <urn:q> ?y } { $this <urn:p> ?y }");
    let two = rule("Two", "CONSTRUCT { ?y <urn:r> ?x } { ?x <urn:q> ?y }");
    [shape, one, two].concat()
}
fn data() -> String {
    format!(
        "<urn:a> {TYPE} <urn:D> .\n<urn:a> <urn:p> _:b .\n<urn:z> <urn:p> _:b .\n\
         <urn:D> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:C> .\n\
         <urn:c> {TYPE} <urn:C> <urn:g> .\n<urn:c> <urn:p> <urn:e> <urn:g> .\n"
    )
}
fn shapes(quads: &[Quad]) -> ShapesGraph {
    let mut graph = ShapesGraph::default();
    for quad in quads {
        let triple = quad.triple();
        let subject = match triple.subject().clone() {
            Subject::Iri(iri) => Term::Iri(iri),
            Subject::BlankNode(node) => Term::BlankNode(node),
            Subject::Extension(never) => match never {},
        };
        let (predicate, object) = (triple.predicate().clone(), triple.object().clone());
        graph.insert(subject, predicate, object).unwrap();
    }
    graph
}
fn engine(rules: &[&str]) -> Engine {
    Engine::new().rule_sets(rules.iter().map(|name| name.parse::<RuleSet>().unwrap()))
}
type Ended = Result<RunEnd, EngineError<Infallible, Infallible>>;
async fn run(engine: &Engine, quads: &[Quad]) -> (Ended, Collected) {
    let mut results = Collected::default();
    let end = engine.run(Batches::new(quads, 5), &mut results).await;
    (end, results)
}

#[tokio::test]
async fn a_run_infers_what_the_command_infers() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("data.nq"), data()).unwrap();
    std::fs::write(directory.path().join("rules.nq"), rules()).unwrap();
    let reader = Reader::new();
    let (data, rules) = (reader.quads(&data()), reader.quads(&rules()));
    let both = [&data[..], &rules].concat();
    for sets in [&[][..], &["rdfs"], &["owl2-rl"]] {
        let name = sets.first().copied().unwrap_or("none");
        for (files, engine, quads) in [
            (&["rules.nq"][..], engine(sets), &both),
            (
                &["--shapes", "rules.nq"],
                engine(sets).shapes(shapes(&rules)),
                &data,
            ),
        ] {
            let options = ["-q", "--no-metadata", "--emit", "inferred", "--rules", name];
            let output = command(
                directory.path(),
                &[&options[..], &["data.nq"], files].concat(),
            );
            // The command tells the blank nodes of its files apart.
            let output = written(&output).replace("_:input1_", "_:");
            let expected: HashSet<_> = reader.quads(&output).into_iter().collect();
            let (end, results) = run(&engine, quads).await;
            assert!(matches!(end.unwrap(), RunEnd::Complete(_)));
            let facts: HashSet<_> = results.facts.iter().cloned().collect();
            let missing: Vec<_> = expected.difference(&facts).collect();
            let more: Vec<_> = facts.difference(&expected).collect();
            assert!(
                missing.is_empty() && more.is_empty(),
                "{name} {files:?}: {missing:#?} {more:#?}"
            );
            let ours = facts.iter().filter(|fact| {
                let predicate = fact.triple().predicate().to_string();
                ["urn:q", "urn:r"].contains(&predicate.as_str())
            });
            assert_eq!(ours.count(), 4, "{name} {files:?}");
            // A run that infers checks what is stated.
            assert_eq!(results.findings.len(), 2, "{:?}", results.findings);
        }
    }
}

#[tokio::test]
async fn rules_that_cannot_be_used_are_a_finding() {
    let reader = Reader::new();
    let bad = rule(
        "Bad",
        "CONSTRUCT { ?x <urn:q> ?y } { GRAPH ?g { ?x <urn:p> ?y } }",
    );
    let quads = reader.quads(&[rules(), data(), bad].concat());
    let (end, results) = run(&engine(&["rdfs"]), &quads).await;
    assert!(!end.unwrap().is_clean());
    let mut unused = results.findings.iter();
    let finding = unused.find(|f| f.kind == FindingKind::UnusedRules).unwrap();
    assert_eq!(finding.focus, reader.term("<urn:Bad>"));
    let FindingDetails::UnusedShapes(ShapesRefusal::Shape(refused)) = &finding.details else {
        panic!("{finding:?}");
    };
    let refused = refused.clone();
    let no_fact = |fact: &Quad| fact.triple().predicate().as_str() != "urn:q";
    assert!(results.facts.iter().all(no_fact), "no other rule runs");
    // The shapes are good all the same.
    let kinds = results.findings.iter();
    assert_eq!(
        kinds
            .filter(|f| matches!(f.kind, FindingKind::Shape(_)))
            .count(),
        2
    );

    // Nothing asks a check for the rules.
    let (end, _) = run(&engine(&["rdfs"]).findings_only(), &quads).await;
    assert!(matches!(end.unwrap(), RunEnd::Complete(_)));
    let asks = format!("<urn:G> <{SH}entailment> <{SH}RulesEntailment> .\n");
    let quads = [quads, reader.quads(&asks)].concat();
    let checks = [
        run(&engine(&["rdfs"]).findings_only(), &quads).await,
        run(&engine(&["rdfs"]).shapes(shapes(&quads)), &[]).await,
    ];
    for (end, _) in checks {
        let Err(EngineError::Shapes(ShapesRefusal::Shape(error))) = end else {
            panic!("{end:?}");
        };
        assert_eq!(error, refused);
    }
}

#[tokio::test]
async fn a_misspelled_variable_of_a_template_is_a_finding() {
    let reader = Reader::new();
    let wrong = rule(
        "Wrong",
        "CONSTRUCT { ?x <urn:q> ?nmae } { ?x <urn:p> ?name }",
    );
    let (rules, data) = (reader.quads(&wrong), reader.quads(&data()));
    let both = [&data[..], &rules].concat();
    for (engine, quads) in [
        (engine(&[]), &both),
        (engine(&[]).shapes(shapes(&rules)), &data),
    ] {
        let (end, results) = run(&engine, quads).await;
        assert!(matches!(end.unwrap(), RunEnd::Complete(_)));
        let told = results.findings.iter().filter_map(|finding| {
            let FindingDetails::UnboundVariable { variable } = &finding.details else {
                return None;
            };
            Some((finding, variable.as_str()))
        });
        let [(finding, "nmae")] = told.collect::<Vec<_>>()[..] else {
            panic!("{:?}", results.findings);
        };
        assert_eq!(finding.focus, reader.term("<urn:Wrong>"));
        assert_eq!(
            finding.kind.severity(),
            inference_engine::engine::Severity::Information
        );
    }
}

#[tokio::test]
async fn an_overturned_not_has_the_name_of_its_rule() {
    let reader = Reader::new();
    let not = "CONSTRUCT { ?x <urn:q> ?y } { ?x <urn:p> ?y FILTER NOT EXISTS { ?x a <urn:K> } }";
    let not = rule("Not", not).replace("<urn:Not>", "_:not");
    let set = format!(
        "<urn:Set> {TYPE} <{SH}RuleSet> .\n<urn:Set> <{SH}ruleProcessor> \"SRL\" .\n\
         <urn:Set> <{SH}hasRule> _:not .\n<urn:G> <{SH}entailment> <urn:Set> .\n"
    );
    let data = "<urn:a> <urn:p> <urn:b> .\n\
                <urn:q> <http://www.w3.org/2000/01/rdf-schema#domain> <urn:K> .\n";
    let quads = reader.quads(&[&not, &set, data].concat());
    let (end, results) = run(&engine(&["rdfs"]), &quads).await;
    assert!(matches!(end, Ok(RunEnd::Complete(_))), "{end:?}");
    let mut findings = results.findings.into_iter();
    let found = findings.find(|finding| finding.kind == FindingKind::OverturnedRule);
    let found = found.unwrap();
    assert_eq!(found.contradicts, Some(reader.term("_:not")));
    let FindingDetails::OverturnedRule(error) = found.details else {
        panic!("{:?}", found.details);
    };
    assert_eq!(*error.shape_rule.unwrap().id(), reader.term("_:not"));
    let expected = ["<urn:a>", TYPE, "<urn:K>"].map(|text| reader.term(text));
    assert_eq!((error.rule, error.facts), (None, vec![expected]));
}

#[tokio::test]
async fn an_engine_with_steps_runs_again_with_other_data() {
    let number = "^^<http://www.w3.org/2001/XMLSchema#integer>";
    let step = |order: usize, query: &str| {
        format!(
            "<urn:S{order}> <{SH}targetSubjectsOf> <urn:p> .\n\
             <urn:S{order}> <{SH}rule> <urn:R{order}> .\n\
             <urn:R{order}> <{SH}order> \"{order}\"{number} .\n\
             <urn:R{order}> <{SH}condition> <urn:C> .\n{}",
            rule(&format!("R{order}"), query)
        )
    };
    let rules = [
        format!("<urn:C> <{SH}nodeKind> <{SH}IRI> .\n"),
        step(1, "CONSTRUCT { $this <urn:q> 1 } { $this <urn:p> 7 }"),
        step(2, "CONSTRUCT { $this <urn:r> <urn:z> } { $this <urn:q> 1 }"),
        step(3, "CONSTRUCT { $this <urn:s> 7 } { $this <urn:r> <urn:z> }"),
    ];
    let reader = Reader::new();
    let engine = engine(&[]).shapes(shapes(&reader.quads(&rules.concat())));
    // The terms of the data have other numbers each time, and `<urn:z>` is not always there.
    let first = format!("<urn:a> <urn:p> \"7\"{number} .\n");
    let second = format!("<urn:z> <urn:o> <urn:y> .\n<urn:z> <urn:p> \"07\"{number} .\n{first}");
    for data in [&first, &second, &first] {
        let (end, results) = run(&engine, &reader.quads(data)).await;
        assert!(matches!(end.unwrap(), RunEnd::Complete(_)));
        let facts: HashSet<_> = results.facts.into_iter().collect();
        let expected = format!(
            "<urn:a> <urn:q> \"1\"{number} .\n<urn:a> <urn:r> <urn:z> .\n\
             <urn:a> <urn:s> \"7\"{number} .\n"
        );
        let expected: HashSet<_> = reader.quads(&expected).into_iter().collect();
        assert_eq!(facts, expected, "{data}");
    }
}
#[tokio::test]
async fn the_classes_of_a_condition_are_those_of_the_data_of_a_run() {
    let step = |order: usize, query: &str| {
        format!(
            "<urn:S{order}> <{SH}targetSubjectsOf> <urn:p> .\n\
             <urn:S{order}> <{SH}rule> <urn:R{order}> .\n\
             <urn:R{order}> <{SH}order> \"{order}\"^^<http://www.w3.org/2001/XMLSchema#integer> .\n\
             <urn:R{order}> <{SH}condition> <urn:C{order}> .\n\
             <urn:C{order}> <{SH}class> <urn:Top> .\n{}",
            rule(&format!("R{order}"), query)
        )
    };
    let rules = [
        step(
            1,
            "CONSTRUCT { $this <urn:q> <urn:y> } { $this <urn:p> ?y }",
        ),
        step(
            2,
            "CONSTRUCT { $this <urn:r> <urn:y> } { $this <urn:q> ?y }",
        ),
    ];
    let reader = Reader::new();
    let below = "<http://www.w3.org/2000/01/rdf-schema#subClassOf>";
    // Each has the same nodes and classes, and another one of these is below `<urn:Top>`.
    let nodes = format!(
        "<urn:a> {TYPE} <urn:A> .\n<urn:a> <urn:p> <urn:y> .\n\
         <urn:b> {TYPE} <urn:B> .\n<urn:b> <urn:p> <urn:y> .\n"
    );
    let graphs = [
        (format!("{nodes}<urn:A> {below} <urn:Top> .\n"), &["a"][..]),
        (
            format!("<urn:B> {below} <urn:M> .\n<urn:M> {below} <urn:Top> .\n{nodes}"),
            &["b"],
        ),
        (nodes.clone(), &[]),
    ];
    for sets in [&[][..], &["rdfs-subclass"], &["rdfs"], &["owl2-rl"]] {
        let new = || engine(sets).shapes(shapes(&reader.quads(&rules.concat())));
        let engine = new();
        for (data, found) in graphs.iter().chain(graphs.iter().rev()) {
            let data = reader.quads(data);
            let facts = async |engine: &Engine| {
                let (end, results) = run(engine, &data).await;
                assert!(matches!(end.unwrap(), RunEnd::Complete(_)));
                results.facts.into_iter().collect::<HashSet<_>>()
            };
            let ours = facts(&engine).await;
            assert_eq!(ours, facts(&new()).await, "{sets:?}");
            let expected = found.iter().map(|node| {
                format!("<urn:{node}> <urn:q> <urn:y> .\n<urn:{node}> <urn:r> <urn:y> .\n")
            });
            let expected: HashSet<_> = reader
                .quads(&expected.collect::<String>())
                .into_iter()
                .collect();
            let of_rules = ours.into_iter().filter(|fact| {
                let predicate = fact.triple().predicate().to_string();
                ["urn:q", "urn:r"].contains(&predicate.as_str())
            });
            assert_eq!(of_rules.collect::<HashSet<_>>(), expected, "{sets:?}");
        }
    }
}
