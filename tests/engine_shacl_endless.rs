//! SHACL rules that go on for ever are told before they run.
#![cfg(feature = "cli")]
mod engine_support;
#[path = "engine_shacl_endless/expressions.rs"]
mod expressions;
use engine_support::{Batches, Reader, command, written};
use inference_engine::{
    engine::{Collected, Engine, FindingDetails, FindingKind, RunEnd},
    shacl::ShapesGraph,
};
use rdf_structural_model::{Quad, Subject, Term};
use std::{num::NonZeroU32, time::Duration};

const TYPE: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#type>";
const SH: &str = "http://www.w3.org/ns/shacl#";
const INTEGER: &str = "http://www.w3.org/2001/XMLSchema#integer";
/// Enough for each rule here that has an end.
const ROUNDS: u32 = 30;

/// A query with `<urn:x>` for each `:x`.
fn spelled_out(query: &str) -> String {
    let mut text = String::new();
    let mut name = false;
    for c in query.chars() {
        if name && !c.is_alphanumeric() {
            text.push('>');
            name = false;
        }
        if c == ':' {
            text += "<urn";
            name = true;
        }
        text.push(c);
    }
    text
}
/// A rule of a shape for the class `:T`. `rest` is more about it, in N-Triples.
fn rule(name: &str, query: &str, rest: &str) -> String {
    let text = spelled_out(query);
    format!(
        "<urn:S> <{SH}targetClass> <urn:T> .\n<urn:S> <{SH}rule> <urn:{name}> .\n\
         <urn:{name}> {TYPE} <{SH}SPARQLRule> .\n<urn:{name}> <{SH}construct> \"{text}\" .\n{rest}"
    )
}
/// A rule with the number of solutions of a pattern for each target.
fn count(name: &str, head: &str, pattern: &str, rest: &str) -> String {
    let query = format!(
        "CONSTRUCT {{ {head} }} WHERE {{ {{ SELECT $this (COUNT(*) AS ?n) {{ {pattern} }} \
         GROUP BY $this }} }}"
    );
    rule(name, &query, rest)
}
fn data() -> String {
    format!(
        "<urn:a> {TYPE} <urn:T> .\n<urn:b> {TYPE} <urn:T> .\n\
         <urn:a> <urn:q> <urn:b> .\n<urn:a> <urn:q> <urn:c> .\n<urn:b> <urn:q> <urn:c> .\n\
         <urn:a> <urn:n> \"1\"^^<{INTEGER}> .\n<urn:b> <urn:n> \"2\"^^<{INTEGER}> .\n"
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
/// The rules that each finding names, and whether the run came to its end.
async fn told(rules: &str) -> (Vec<Vec<String>>, bool) {
    let reader = Reader::new();
    let engine = Engine::new()
        .rule_sets([])
        .max_rounds(NonZeroU32::new(ROUNDS).unwrap())
        .shapes(shapes(&reader.quads(rules)));
    let mut results = Collected::default();
    let data = reader.quads(&data());
    let run = engine.run(Batches::new(&data, 5), &mut results);
    let end = tokio::time::timeout(Duration::from_secs(60), run).await;
    let end = end.expect("a run has so few rounds").unwrap();
    let findings = results.findings.iter().filter_map(|finding| {
        let FindingDetails::EndlessRules { rules } = &finding.details else {
            return None;
        };
        assert_eq!(finding.kind, FindingKind::EndlessRules);
        assert_eq!(finding.focus, rules[0]);
        let names = rules.iter().map(|rule| match rule {
            Term::Iri(iri) => iri.as_str().replace("urn:", ""),
            rule => panic!("{rule:?}"),
        });
        Some(names.collect())
    });
    (findings.collect(), matches!(end, RunEnd::Complete(_)))
}

#[tokio::test]
async fn rules_without_end_are_told_and_others_are_not() {
    let once =
        format!("<urn:R> <{SH}runOnce> \"true\"^^<http://www.w3.org/2001/XMLSchema#boolean> .\n");
    let later = format!("<urn:Copy> <{SH}layer> \"1\"^^<{INTEGER}> .\n");
    let found = "$this :found ?n";
    let copy = "CONSTRUCT { $this :q ?n } WHERE { $this :found ?n }";
    let step = "CONSTRUCT { $this :n ?m } WHERE { $this :n ?n BIND (?n + 1 AS ?m) }";
    let up = "CONSTRUCT { $this :m ?m } WHERE { $this :n ?n BIND (?n + 1 AS ?m) }";
    let back = "CONSTRUCT { $this :n ?m } WHERE { $this :m ?m }";
    let both = |one: String, other: String| [one, other].concat();
    let max = "CONSTRUCT { $this :n ?m } WHERE { { SELECT $this (MAX(?n) AS ?m) { $this :n ?n } \
               GROUP BY $this } }";
    for (what, rules, expected) in [
        (
            "own count",
            count("R", "$this :q ?n", "$this :q ?o", ""),
            &[&["R"][..]][..],
        ),
        (
            "any property",
            count("R", found, "$this ?p ?o", ""),
            &[&["R"]],
        ),
        (
            "a path with !",
            count("R", found, "$this !:p ?o", ""),
            &[&["R"]],
        ),
        (
            "a path with +",
            count("R", "$this :q ?n", "$this :q+ ?o", ""),
            &[&["R"]],
        ),
        ("a counter", rule("R", step, ""), &[&["R"]]),
        (
            "two rules that count together",
            both(
                count("Count", found, "$this :q ?o", ""),
                rule("Copy", copy, ""),
            ),
            &[&["Count", "Copy"]],
        ),
        (
            "two rules with a counter",
            both(rule("Up", up, ""), rule("Back", back, "")),
            &[&["Up", "Back"]],
        ),
        (
            "two circles",
            both(
                rule("Step", step, ""),
                count("R", "$this :q ?n", "$this :q ?o", ""),
            ),
            &[&["Step"], &["R"]],
        ),
        (
            "a new node that is a target",
            rule(
                "R",
                "CONSTRUCT { $this :part [ a :T ] } WHERE { $this a :T }",
                "",
            ),
            &[&["R"]],
        ),
        (
            "another property",
            count("R", found, "$this :q ?o", ""),
            &[],
        ),
        (
            "a term that is always the same",
            count("R", "$this :q :many", "$this :q ?o", ""),
            &[],
        ),
        ("once", count("R", "$this :q ?n", "$this :q ?o", &once), &[]),
        ("the largest value", rule("R", max, ""), &[]),
        (
            "the text of a value",
            rule(
                "R",
                "CONSTRUCT { $this :n ?m } WHERE { $this :n ?n BIND (STR(?n) AS ?m) }",
                "",
            ),
            &[],
        ),
        (
            "a counter over stated numbers",
            rule(
                "R",
                "CONSTRUCT { $this :n ?m } WHERE { $this :n ?n . :list :allows ?n \
                 BIND (?n + 1 AS ?m) }",
                "",
            ),
            &[],
        ),
        // How often a group has the same node does not depend on the groups that there are.
        (
            "a number for each own number",
            rule(
                "R",
                "CONSTRUCT { :b :of ?n } WHERE { { SELECT ?v (COUNT(*) AS ?n) \
                 { ?y :of ?v . :b :q ?o } GROUP BY ?v } }",
                "",
            ),
            &[],
        ),
        (
            "a class",
            count("R", "$this a :Many", "$this a ?o", ""),
            &[],
        ),
        (
            "a path without it",
            count("R", found, "$this !(:p|:found) ?o", ""),
            &[],
        ),
        (
            "a filter for the property",
            count("R", found, "$this ?p ?o FILTER (?p != :found )", ""),
            &[],
        ),
        (
            "a filter for several properties",
            count(
                "R",
                found,
                "$this ?p ?o FILTER (?p NOT IN ( :p , :found ))",
                "",
            ),
            &[],
        ),
        (
            "a later layer",
            both(
                count("Count", found, "$this :q ?o", ""),
                rule("Copy", copy, &later),
            ),
            &[],
        ),
        (
            "a second rule without the number",
            both(
                count("Count", found, "$this :q ?o", ""),
                rule(
                    "Copy",
                    "CONSTRUCT { $this :q :many } WHERE { $this :found ?n }",
                    "",
                ),
            ),
            &[],
        ),
        (
            "another own triple",
            count("R", "$this :found ?n ; :done true", "$this :done ?o", ""),
            &[],
        ),
        (
            "a new node that is no target",
            rule("R", "CONSTRUCT { $this :part [ a :Part ] } WHERE { }", ""),
            &[],
        ),
        (
            "a new node of a stated value",
            rule(
                "R",
                "CONSTRUCT { ?y :of [ :is ?y ] } WHERE { $this :q ?y }",
                "",
            ),
            &[],
        ),
    ] {
        let (told, has_end) = told(&rules).await;
        assert_eq!(told, expected, "{what}");
        assert_eq!(has_end, expected.is_empty(), "{what}");
    }
}

/// A counter with a filter, and another rule.
fn counter(calculation: &str, filter: &str, more: &str) -> String {
    let query = format!(
        "CONSTRUCT {{ $this :n ?m }} WHERE {{ $this :n ?n {filter} BIND ({calculation} AS ?m) }}"
    );
    [rule("R", &query, ""), more.to_owned()].concat()
}

#[tokio::test]
async fn a_counter_with_a_limit_is_not_told() {
    for (calculation, filter) in [
        ("?n + 1", "FILTER (?n < 5)"),
        ("1 + ?n", "FILTER (?n <= 5)"),
        ("?n + 2", "FILTER (5 > ?n)"),
        ("?n + 1", "FILTER (5 >= ?n && ?n != 3)"),
        ("?n - 1", "FILTER (?n > -5)"),
        ("?n - 1", "FILTER (-5 <= ?n)"),
        // The new value has the limit.
        ("?n + 1", "FILTER (?m < 5)"),
        ("?n - 1", "FILTER (?m >= -5)"),
    ] {
        let found = told(&counter(calculation, filter, "")).await;
        assert_eq!(found, (vec![], true), "{calculation} {filter}");
    }
    // Two counters stop each other's results as well.
    let down =
        "CONSTRUCT { $this :n ?m } WHERE { $this :n ?n FILTER (?n > 0) BIND (?n - 1 AS ?m) }";
    let both = counter("?n + 1", "FILTER (?n < 5)", &rule("Down", down, ""));
    assert_eq!(told(&both).await, (vec![], true));
}

#[tokio::test]
async fn a_counter_with_another_filter_is_told() {
    let endless = |rules: &[&str]| vec![rules.iter().map(|rule| (*rule).to_owned()).collect()];
    for (calculation, filter, has_end) in [
        // The other direction.
        ("?n - 1", "FILTER (?n < 5)", false),
        ("?n + 1", "FILTER (?n > -5)", false),
        ("?n + 1", "FILTER (5 < ?m || ?m < 5000)", false),
        // The limit is for another variable.
        ("?n + 1", ". $this :n ?k FILTER (?k < 5)", false),
        // It is no limit in each case.
        ("?n + 1", "FILTER (?n < 5 || $this = :a)", false),
        ("?n + 1", "FILTER (!(?n < 0))", false),
        (
            "?n + 1",
            "FILTER NOT EXISTS { $this :q ?x . ?x :q ?n FILTER (?n < 5) }",
            false,
        ),
        // These have an end, and nobody looks closer.
        ("?n * 2", "FILTER (?n < 5)", true),
        ("?n + 1.0", "FILTER (?n < 5)", true),
        ("?n + 1", "FILTER (?n < 5e0)", true),
        ("?n + ?n", "FILTER (?n < 5)", true),
    ] {
        let found = told(&counter(calculation, filter, "")).await;
        assert_eq!(found, (endless(&["R"]), has_end), "{calculation} {filter}");
    }
    // Another rule of the circle has no limit.
    let twice = "CONSTRUCT { $this :n ?m } WHERE { $this :n ?n BIND (?n * 2 AS ?m) }";
    let both = counter("?n + 1", "FILTER (?n < 5)", &rule("Twice", twice, ""));
    assert_eq!(told(&both).await, (endless(&["R", "Twice"]), false));
}

#[test]
fn the_command_warns_unless_it_has_a_limit() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("data.nt"), data()).unwrap();
    std::fs::write(
        directory.path().join("rules.nt"),
        counter("?n * 2", "FILTER (?n < 5)", ""),
    )
    .unwrap();
    let message = "rule <urn:R> can give itself new values again and again, so the run may not end";
    for (options, is_told) in [
        (&[][..], true),
        (&["--max-rounds", "30"], false),
        (&["--quiet"], false),
    ] {
        for files in [&["rules.nt"][..], &["--shapes", "rules.nt"]] {
            let options = [&["data.nt"][..], files, options].concat();
            let output = command(directory.path(), &options);
            let errors = std::str::from_utf8(&output.stderr).unwrap();
            assert_eq!(output.status.code(), Some(0), "{errors}");
            let warning = format!("{message}; --max-rounds limits it\n");
            assert_eq!(
                errors.matches(&warning).count(),
                usize::from(is_told),
                "{options:?}: {errors}"
            );
            let report = written(&output);
            assert_eq!(report.matches(message).count(), 1, "{options:?}");
            assert!(report.contains("data-quality#RulesMayNotEnd>"));
            assert!(report.contains("shacl#conforms> \"true\""));
        }
    }
}
#[test]
fn a_rule_without_an_iri_has_the_name_of_its_shape() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("data.nt"), data()).unwrap();
    let rules = counter("?n * 2", "FILTER (?n < 5)", "").replace("<urn:R>", "_:r");
    std::fs::write(directory.path().join("rules.nt"), rules).unwrap();
    let output = command(directory.path(), &["data.nt", "--shapes", "rules.nt"]);
    let errors = String::from_utf8(output.stderr).unwrap();
    let message = "a rule of shape <urn:S> can give itself new values";
    assert!(errors.contains(message), "{errors}");
}
