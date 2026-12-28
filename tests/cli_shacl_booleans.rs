//! The order of `xsd:boolean` in rules, in queries that the store evaluates, and in conditions.
//! `false` is less than `true` (SPARQL 1.2, 17.3 and 15.1).
#![cfg(feature = "cli")]
use std::process::{Command, Stdio};

const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
";
/// A boolean and a number have no order between them.
const DATA: &str = ":a :low false ; :high true .
:b :low true ; :high false .
:c :low true ; :high true .
:d :low false ; :high \"0\"^^xsd:boolean .
:e :low false ; :high 1 .
";
const NAMES: &str = ":G a sh:ShapesGraph ; sh:declare [ sh:prefix \"\" ;
    sh:namespace \"http://e.org/\" ] . ";
/// It puts the evaluation of the store in the place of rules, and changes nothing else.
const STORE: &str = "OPTIONAL { ?none :none ?no }";

/// What the rules find to be out, in one word.
fn out(rules: &str) -> String {
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in [("data.ttl", DATA), ("rules.ttl", &[NAMES, rules].concat())] {
        std::fs::write(folder.path().join(name), format!("{PREFIXES}{text}")).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(folder.path())
        .args(["data.ttl", "--shapes", "rules.ttl", "--rules", "none"])
        .args(["--emit", "inferred", "--no-metadata"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{errors}");
    let text = String::from_utf8(output.stdout).unwrap();
    let names = text.lines().map(|line| {
        let name = line.strip_prefix("<http://e.org/").unwrap();
        name.split_once('>').unwrap().0
    });
    let mut names: Vec<_> = names.collect();
    names.sort_unstable();
    names.concat()
}
fn rule(head: &str, pattern: &str, tail: &str) -> String {
    format!(
        ":R a sh:SPARQLRule ; sh:construct \"CONSTRUCT {{ {head} :is :out }} WHERE {{ {pattern} }} {tail}\" . "
    )
}

#[test]
fn filters_compare_booleans() {
    for (filter, expected) in [
        ("?low < ?high", "a"),
        ("?low > ?high", "b"),
        ("?low <= ?high", "acd"),
        ("?low >= ?high", "bcd"),
        // The error of `:e` stays one.
        ("!(?low < ?high)", "bcd"),
        ("?low < true", "ade"),
        ("?low >= true", "bc"),
    ] {
        for more in ["", STORE] {
            let pattern = format!("?s :low ?low ; :high ?high {more} FILTER ({filter})");
            assert_eq!(out(&rule("?s", &pattern, "")), expected, "{pattern}");
        }
    }
}
#[test]
fn aggregates_and_order_by_compare_booleans() {
    for more in ["", STORE] {
        for (aggregate, expected) in [("MIN", "false"), ("MAX", "true")] {
            for value in ["false", "true"] {
                let pattern = format!(
                    "{{ SELECT ({aggregate}(?low) AS ?n) {{ ?s :low ?low {more} }} }} FILTER (?n = {value})"
                );
                let found = out(&rule(":it", &pattern, ""));
                let expected = if value == expected { "it" } else { "" };
                assert_eq!(found, expected, "{pattern}");
            }
        }
    }
    let pattern = "?s :low ?low FILTER (?s IN (:a, :b))";
    for (order, expected) in [("?low", "a"), ("DESC(?low)", "b")] {
        let tail = format!("ORDER BY {order} LIMIT 1");
        assert_eq!(out(&rule("?s", pattern, &tail)), expected, "{tail}");
    }
}
#[test]
fn conditions_compare_booleans() {
    for (constraint, expected) in [
        ("sh:lessThan :high", "a"),
        ("sh:lessThanOrEquals :high", "acd"),
        ("sh:minInclusive true", "bc"),
        ("sh:minExclusive false", "bc"),
        ("sh:maxInclusive false", "ade"),
        ("sh:maxExclusive true", "ade"),
    ] {
        let rules = format!(
            ":S sh:targetSubjectsOf :low ; sh:rule :R . :R sh:condition :Good .
            :Good a sh:NodeShape ; sh:property [ sh:path :low ; {constraint} ] . {}",
            rule("$this", "$this :low ?low", "")
        );
        assert_eq!(out(&rules), expected, "{constraint}");
    }
}
