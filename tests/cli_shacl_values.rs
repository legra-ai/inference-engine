//! Runs with SHACL rules in which a `BIND` has no value for some solutions.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeSet,
    path::Path,
    process::{Command, Output, Stdio},
};
use tempfile::TempDir;

const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
:G a sh:ShapesGraph ; sh:declare [ sh:prefix \"\" ; sh:namespace \"http://e.org/\" ] ,
    [ sh:prefix \"sh\" ; sh:namespace \"http://www.w3.org/ns/shacl#\" ] ,
    [ sh:prefix \"rdf\" ; sh:namespace \"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" ] .
";
fn folder(data: &str, rules: &str) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in [("data.ttl", data), ("rules.ttl", rules)] {
        std::fs::write(folder.path().join(name), format!("{PREFIXES}{text}")).unwrap();
    }
    folder
}
fn rule(name: &str, rest: &str, query: &str) -> String {
    format!(":{name} a sh:SPARQLRule {rest} ; sh:construct \"CONSTRUCT {query}\" . ")
}
/// A rule for the target nodes that `target` says.
fn shape(target: &str, query: &str) -> String {
    format!(":S {target} ; sh:rule :R . {}", rule("R", "", query))
}
fn run(folder: &Path, args: &str) -> Output {
    let args = format!("data.ttl --shapes rules.ttl --no-metadata {args}");
    Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(folder)
        .args(args.split_whitespace())
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}
/// The inferred statements in short, without those about terms of the standards.
fn inferred(folder: &Path, args: &str) -> BTreeSet<String> {
    let output = run(folder, &format!("--emit inferred {args}"));
    assert_eq!(output.status.code(), Some(0), "{args}: {}", errors(&output));
    let text = std::str::from_utf8(&output.stdout).unwrap();
    let lines = text.lines().filter(|line| !line.contains("//www.w3.org/"));
    let short = |line: &str| {
        let line = line.strip_suffix(" .").unwrap();
        line.replace("<http://e.org/", "").replace('>', "")
    };
    lines.map(short).collect()
}
#[track_caller]
fn assert_infers(data: &str, rules: &str, expected: &[&str]) {
    let expected: BTreeSet<_> = expected.iter().map(|one| (*one).to_owned()).collect();
    let folder = folder(data, rules);
    for options in [
        "--rules none",
        "--rules none --workers 1 --max-memory 1",
        "--rules rdfs",
        "--rules owl2-rl",
    ] {
        assert_eq!(inferred(folder.path(), options), expected, "{options}");
    }
}

#[test]
fn a_triple_that_does_not_need_the_value_stays() {
    // An addition of a node has no value.
    let data = ":a :p 1 . :b :p :x . :c :p 2 , :y .";
    for (rest, expected) in [
        (
            "",
            &[
                "a is done",
                "a next low",
                "b is done",
                "c is done",
                "c next high",
            ][..],
        ),
        (
            "FILTER (BOUND(?z))",
            &["a is done", "a next low", "c is done", "c next high"],
        ),
        ("FILTER (!BOUND(?z))", &["b is done", "c is done"]),
        (
            "FILTER (COALESCE(?z, :none) = :none)",
            &["b is done", "c is done"],
        ),
        // An error in one side of || is no matter if the other is true.
        (
            "FILTER (isIRI(?y) || ?z = :low)",
            &["a is done", "a next low", "b is done", "c is done"],
        ),
    ] {
        let query = format!(
            "{{ $this :next ?z ; :is :done }} {{ $this :p ?y BIND (IF(?y < 2, :low, :high) AS ?z) {rest} }}"
        );
        assert_infers(data, &shape("sh:targetSubjectsOf :p", &query), expected);
    }
}
#[test]
fn a_later_value_can_use_that_there_is_none() {
    let query = "{ ?x :first ?a ; :second ?b ; :is :done } { ?x :p ?y
        BIND (IF(?y < 2, :low, :high) AS ?a) BIND (COALESCE(?a, ?y) AS ?b) }";
    assert_infers(
        ":a :p 1 . :b :p :x .",
        &rule("R", "", &query.replace('\n', " ")),
        &[
            "a first low",
            "a is done",
            "a second low",
            "b is done",
            "b second x",
        ],
    );
}
#[test]
fn a_not_exists_looks_for_any_value_without_one() {
    let query = "{ ?x :first ?a ; :is :free } { ?x :p ?y BIND (IF(?y < 2, :low, :high) AS ?a)
        FILTER NOT EXISTS { ?x :q ?a } }";
    assert_infers(
        ":a :p 1 ; :q :high . :b :p 1 ; :q :low . :c :p :x ; :q :low . :d :p :x .",
        &rule("R", "", &query.replace('\n', " ")),
        &["a first low", "a is free", "d is free"],
    );
}
#[test]
fn a_pattern_can_give_the_value() {
    let query = "{ ?x :first ?a ; :is :found } { ?x :p ?y BIND (IF(?y < 2, :low, :high) AS ?a)
        ?x :q ?a }";
    assert_infers(
        ":a :p 1 ; :q :high . :b :p 1 ; :q :low . :c :p :x ; :q :low .",
        &rule("R", "", &query.replace('\n', " ")),
        &["b first low", "b is found", "c first low", "c is found"],
    );
}
/// What the subject has beside its values, for each new node.
fn new_nodes(facts: &BTreeSet<String>) -> Vec<Vec<String>> {
    let mut nodes = std::collections::BTreeMap::<&str, Vec<String>>::new();
    for fact in facts {
        let parts: Vec<_> = fact.split(' ').collect();
        let [subject, property, object] = parts[..] else {
            panic!("{fact}");
        };
        match object.starts_with("_:") {
            true => nodes
                .entry(object)
                .or_default()
                .push(format!("of {subject}")),
            false => nodes
                .entry(subject)
                .or_default()
                .push(format!("{property} {object}")),
        }
    }
    let mut nodes: Vec<_> = nodes.into_values().collect();
    nodes.iter_mut().for_each(|node| node.sort());
    nodes.sort();
    nodes
}
#[test]
fn a_solution_has_one_new_node_in_all_its_triples() {
    let query = "{ ?x :new [ :first ?a ; :second ?b ; :of ?y ] } { ?x :p ?y
        BIND (IF(?y < 2, :low, :high) AS ?a) BIND (IF(isIRI(?y), ?y, IRI(?y)) AS ?b) }";
    let rules = rule("R", "", &query.replace('\n', " "));
    let folder = folder(":x :p 1 , :i , \"http://e.org/s\" .", &rules);
    for options in [
        "--rules none",
        "--rules none --max-memory 1",
        "--rules rdfs",
    ] {
        let options = format!("{options} ");
        let output = run(folder.path(), &format!("--emit inferred {options}"));
        let text = String::from_utf8(output.stdout).unwrap();
        let text = text.replace("\"1\"^^<http://www.w3.org/2001/XMLSchema#integer>", "<one>");
        let facts = text.lines().filter(|line| !line.contains("//www.w3.org/"));
        let facts = facts.map(|line| {
            let line = line
                .strip_suffix(" .")
                .unwrap()
                .replace("<http://e.org/", "");
            line.replace(['<', '>', '"'], "")
                .replace("http://e.org/s", "s")
        });
        let nodes = new_nodes(&facts.collect());
        assert_eq!(
            nodes,
            [
                vec!["first low", "of one", "of x"],
                vec!["of i", "of x", "second i"],
                vec!["of s", "of x", "second s"],
            ],
            "{options}"
        );
    }
}
#[test]
fn many_variables_can_have_no_value() {
    // These would become more than 16 rules, so the query is evaluated.
    let binds: String = (0..5)
        .map(|n| format!("BIND (IF(?y + {n} < 3, :low, :high) AS ?v{n}) "))
        .collect();
    let head: String = (0..5).map(|n| format!("; :v ?v{n} ")).collect();
    let query = format!("{{ ?x :is :done {head} }} {{ ?x :p ?y {binds} }}");
    let data = ":a :p 1 . :b :p :c .";
    let folder = folder(data, &rule("R", "", &query));
    for options in ["--rules none", "--rules none --max-memory 1"] {
        assert_eq!(inferred(folder.path(), options).len(), 4, "{options}");
    }
    // With a filter, there is only one.
    let bound: String = (0..5).map(|n| format!("FILTER (BOUND(?v{n})) ")).collect();
    let query = query.replace(" }", &format!(" {bound} }}"));
    let query = query.replacen(&format!(" {bound} }}"), " }", 1);
    assert_eq!(query.matches("BOUND").count(), 5);
    let folder = self::folder(data, &rule("R", "", &query));
    assert_eq!(inferred(folder.path(), "--rules none").len(), 3);
}
/// The data has no integer, and only an integer shows that the range is wrong.
#[test]
fn the_datatype_of_a_new_value_is_interpreted() {
    let data = ":a :p :b . :n <http://www.w3.org/2000/01/rdf-schema#range> \
        <http://www.w3.org/2001/XMLSchema#boolean> .";
    for more in ["", "OPTIONAL { ?y :q ?z }"] {
        let query =
            format!("{{ $this :n ?n }} {{ $this :p ?y {more} BIND (STRLEN(STR(?y)) AS ?n) }}");
        let folder = folder(data, &shape("sh:targetNode :a", &query));
        let output = run(folder.path(), "--rules rdfs --strict");
        assert_eq!(output.status.code(), Some(1), "{more}");
        assert!(errors(&output).contains("does not contain its value"));
    }
}
