//! A filter is tested as soon as its variables have a value, so the patterns after it are read
//! for the matches that are left.
#![cfg(feature = "cli")]
mod sparql_rl_command_support;
use sparql_rl_command_support::{Scene, set};
use std::collections::BTreeSet;

/// Each of six properties has eight values, so all of them together have 262,144 matches for a
/// node.
const PROPERTIES: usize = 6;
const VALUES: usize = 8;
/// Far fewer rows than for these matches.
const STEPS: &str = "5000";

fn data() -> String {
    let rows = (0..PROPERTIES).flat_map(|p| (0..VALUES).map(move |value| (p, value)));
    let facts = rows.map(|(p, value)| format!(":a :p{p} {value} . :b :p{p} {} . ", value + 100));
    facts.collect()
}
/// Something for each property.
fn each(text: impl Fn(usize) -> String) -> String {
    (0..PROPERTIES).map(text).collect()
}
fn shape_rule(query: &str) -> String {
    format!(
        "@prefix sh: <http://www.w3.org/ns/shacl#> .
        :G a sh:ShapesGraph ; sh:declare [ sh:prefix '' ; sh:namespace 'http://example.org/' ] .
        :R a sh:SPARQLRule ; sh:construct \"CONSTRUCT {query}\" ."
    )
}
/// The rule for few steps, in a shapes graph or in a file of its own.
fn assert_few_steps(data: &str, (name, rules): (&str, &str), expected: &[&str]) {
    let scene = Scene::new(&[("d.ttl", data), (name, rules)]);
    let limits = ["--max-steps", STEPS, "--emit", "inferred"];
    let small = ["--max-memory", "1", "--workers", "2"];
    let files: &[&str] = match name {
        "r.srl" => &["--rules", "r.srl", "d.ttl"],
        _ => &["--rules", "none", "--shapes", name, "d.ttl"],
    };
    let expected: BTreeSet<_> = expected.iter().map(|fact| (*fact).to_owned()).collect();
    for memory in [&[][..], &small] {
        let found = scene.facts(&[&limits[..], memory, files].concat());
        assert_eq!(found, expected, "{rules}");
    }
}

#[test]
fn filters_beside_a_calculated_value() {
    let patterns = each(|p| format!("?x :p{p} ?v{p} . "));
    let filters = each(|p| format!("FILTER (?v{p} + 1 = {}) ", p + 1));
    for body in [
        format!("{patterns} {filters} BIND (?v0 + ?v5 AS ?y)"),
        format!("{filters} {patterns} BIND (?v0 + ?v5 AS ?y)"),
    ] {
        let rule = shape_rule(&format!("{{ ?x :sum ?y }} {{ {body} }}"));
        assert_few_steps(&data(), ("s.ttl", &rule), &[":a :sum \"5\""]);
    }
}
#[test]
fn filters_that_compare_two_patterns() {
    // The first of each pair of values leaves one of the second.
    let patterns = each(|p| format!("?x :p{p} ?v{p} . "));
    let filters = (1..PROPERTIES).map(|p| format!("FILTER (?v{p} = ?v{}) ", p - 1));
    let filters: String = filters.collect();
    let body = format!("{patterns} {filters} FILTER (?v0 = 7 || ?v0 = 107) BIND (?v5 * 2 AS ?y)");
    let rule = shape_rule(&format!("{{ ?x :twice ?y }} {{ {body} }}"));
    let expected = [":a :twice \"14\"", ":b :twice \"214\""];
    assert_few_steps(&data(), ("s.ttl", &rule), &expected);
}
#[test]
fn filters_of_a_rule_file() {
    let patterns = each(|p| format!("?x :p{p} ?v{p} . FILTER (?v{p} = {p}) "));
    let rule = format!("RULE {{ ?x :sum ?y }} WHERE {{ {patterns} SET (?y := ?v0 + ?v5) }}");
    assert_few_steps(&data(), ("r.srl", &rule), &[":a :sum \"5\""]);
}
/// Each `|` is a variable for the property, with a filter for the two that it can be.
#[test]
fn paths_with_alternatives_beside_a_calculated_value() {
    let patterns = each(|p| format!("?x (:q{p}|:none) ?v{p} . "));
    let mut data = each(|p| format!(":a :q{p} {p} . "));
    data += ":a :other 6 . :a :another 7 .";
    let rule = shape_rule(&format!(
        "{{ ?x :last ?y }} {{ {patterns} BIND (?v5 AS ?y) }}"
    ));
    assert_few_steps(&data, ("s.ttl", &rule), &[":a :last \"5\""]);
}
/// A filter for a calculated value waits for it, and an error drops the match.
#[test]
fn filters_that_have_to_wait() {
    let data = ":a :n 1 ; :m 2 . :b :n 1 ; :m 'x' . :c :n 5 ; :m 6 .";
    let body = "?x :n ?n . ?x :m ?m . BIND (?n + ?m AS ?s) FILTER (?s < 9) FILTER (?m > 1)";
    let rule = shape_rule(&format!("{{ ?x :s ?s }} {{ {body} }}"));
    let scene = Scene::new(&[("d.ttl", data), ("s.ttl", &rule)]);
    let found = scene.facts(&[
        "--rules", "none", "--emit", "inferred", "--shapes", "s.ttl", "d.ttl",
    ]);
    assert_eq!(found, set([":a :s \"3\""]));
}
/// `VALUES` and `OPTIONAL` make a query that becomes no rule.
#[test]
fn filters_of_a_query_that_becomes_no_rule() {
    let patterns = each(|p| format!("?x :p{p} ?v{p} . "));
    let filters = each(|p| format!("FILTER (?v{p} + 1 = {}) ", p + 1));
    for body in [
        format!("VALUES ?y {{ 5 }} {patterns} {filters}"),
        format!("{patterns} OPTIONAL {{ ?x :none ?none }} {filters} BIND (?v0 + ?v5 AS ?y)"),
    ] {
        let rule = shape_rule(&format!("{{ ?x :sum ?y }} {{ {body} }}"));
        assert_few_steps(&data(), ("s.ttl", &rule), &[":a :sum \"5\""]);
    }
}
/// A term over the size limit ends the run, unless a filter drops its match before.
#[test]
fn long_values_of_matches_that_a_filter_drops() {
    let text = "x".repeat(300);
    let data = format!(":a :text '{text}' ; :n 1 .");
    let limit = ["--max-term-bytes", "500"];
    let files = [
        "--rules", "none", "--emit", "inferred", "--shapes", "s.ttl", "d.ttl",
    ];
    let optional = "OPTIONAL { ?x :none ?none }";
    for (least, is_kept, more) in [
        (1, true, ""),
        (2, false, ""),
        (1, true, optional),
        (2, false, optional),
    ] {
        let body = format!(
            "?x :text ?t . ?x :n ?n . {more} BIND (CONCAT(?t, ?t) AS ?y) FILTER (?n >= {least})"
        );
        let rule = shape_rule(&format!("{{ ?x :twice ?y }} {{ {body} }}"));
        let scene = Scene::new(&[("d.ttl", &data), ("s.ttl", &rule)]);
        let arguments = [&limit[..], &files].concat();
        if is_kept {
            let message = scene.refusal(&arguments);
            assert!(message.contains("term byte limit exceeded"), "{message}");
            assert_eq!(scene.facts(&files).len(), 1);
        } else {
            assert_eq!(scene.facts(&arguments), set([]));
        }
    }
}
