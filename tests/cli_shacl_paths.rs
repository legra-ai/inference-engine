//! Runs with property paths in SHACL rules that are repeated.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeSet,
    path::Path,
    process::{Command, Output, Stdio},
};
use tempfile::TempDir;

const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix shnex: <http://www.w3.org/ns/shacl-node-expr#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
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
fn a_path_ends_also_if_the_data_has_a_cycle() {
    let data = ":a :p :b . :b :p :c . :c :p :a . :c :p :d . :x :p :a .";
    for (path, expected) in [
        (
            "$this :p* ?y",
            &["a to a", "a to b", "a to c", "a to d"][..],
        ),
        ("$this :p+ ?y", &["a to a", "a to b", "a to c", "a to d"]),
        ("$this :p? ?y", &["a to a", "a to b"]),
        ("?y :p* $this", &["a to a", "a to b", "a to c", "a to x"]),
        (
            "$this (:p/:p)+ ?y",
            &["a to a", "a to b", "a to c", "a to d"],
        ),
        ("$this ^:p/:p* :d . $this :p ?y", &["a to b"]),
    ] {
        let rules = shape(
            "sh:targetNode :a",
            &format!("{{ $this :to ?y }} {{ {path} }}"),
        );
        assert_infers(data, &rules, expected);
    }
}
#[test]
fn a_path_without_steps_leads_to_the_same_node() {
    // A node that is in no statement, as a target node, a constant, and in a NOT EXISTS.
    let data = ":a :p :b .";
    assert_infers(
        data,
        &shape("sh:targetNode :alone", "{ $this :to ?y } { $this :p* ?y }"),
        &["alone to alone"],
    );
    assert_infers(
        data,
        &rule("R", "", "{ ?y :is :it } { :alone :p? ?y }"),
        &["alone is it"],
    );
    assert_infers(
        data,
        &rule(
            "R",
            "",
            "{ ?x :is :it } { ?x :p ?z BIND (:alone AS ?y) FILTER (BOUND(?y)) FILTER NOT EXISTS { ?y :p* :alone } }",
        ),
        &[],
    );
    // A literal, too.
    let both = shape(
        "sh:targetNode 5",
        "{ :l :to ?y . :m :from ?z } { $this :p* ?y . ?z :p* $this }",
    );
    let five = "\"5\"^^<http://www.w3.org/2001/XMLSchema#integer";
    let folder = folder(data, &both);
    let output = run(folder.path(), "--emit inferred --rules none");
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(text.lines().count(), 2, "{text}");
    assert!(text.lines().all(|line| line.contains(five)), "{text}");
}
#[test]
fn a_variable_stands_for_the_nodes_of_the_graph() {
    // No end has a value: every subject and object, but no predicate.
    let data = ":a :p :b . :b :q :c .";
    let all = rule("R", "", "{ ?y :is :it } { ?x :p* ?y }");
    let folder = folder(data, &all);
    let is_it: BTreeSet<_> = ["a is it", "b is it", "c is it", "it is it"]
        .map(str::to_owned)
        .into();
    let mut found = inferred(folder.path(), "--rules none");
    // The shapes graph has some, too.
    found.retain(|fact| !fact.starts_with("G ") && !fact.starts_with("_:"));
    assert_eq!(found, is_it);
    // What a query calculates is the value of a variable, and not a term in the path.
    let made = rule(
        "R",
        "",
        "{ ?y :is :it } { { ?a :p ?b BIND (IRI(CONCAT(STR(?a), ?end)) AS ?x) FILTER (BOUND(?x)) } ?x :p* ?y }",
    );
    let at = |end: &str| made.replace("?end", &format!("'{end}'"));
    assert_infers(data, &at("1"), &[]);
    assert_infers(
        &format!("{data} :a1 :p :c ."),
        &at("1"),
        &["a1 is it", "c is it"],
    );
}
#[test]
fn how_often_a_solution_comes_counts() {
    // From :a there are two ways to :c, and the repeated part leads to each node once.
    let data = ":a :p :b1, :b2 . :b1 :q :c . :b2 :q :c . :c :q :d1, :d2 . :d1 :q :e . :d2 :q :e .";
    for (path, number) in [
        (":p/:q", 2),
        (":p/:q+", 8),
        ("(:p/:q)+", 1),
        (":p/:q/:q*", 8),
        ("(:p|:q)+", 6),
        (":p/(:q|:p)/:q", 4),
    ] {
        let query = format!(
            "{{ $this :n ?n }} {{ {{ SELECT $this (COUNT(?y) AS ?n) {{ $this {path} ?y }} GROUP BY $this }} FILTER (?n = {number}) }}"
        );
        let query = query.replace(":n ?n", ":is :right");
        let rules = shape("sh:targetNode :a", &query);
        assert_infers(data, &rules, &["a is right"]);
    }
}
#[test]
fn rules_and_rule_sets_feed_a_path() {
    // The path leads over what other rules, and the rule itself, infer.
    let data = ":a :p1 :b . :b :q :c . :c :s :d . :p1 rdfs:subPropertyOf :p .";
    let rules = [
        rule("A", "", "{ ?x :p ?y } { ?x :q ?y }"),
        rule("B", "", "{ ?x :p ?y } { ?x :s ?y . :a :p* ?x }"),
        rule("C", "", "{ :a :to ?y } { :a :p+ ?y }"),
    ]
    .concat();
    let folder = folder(data, &rules);
    let found = |options: &str| {
        let mut found = inferred(folder.path(), options);
        found.retain(|fact| fact.starts_with("a to"));
        found.into_iter().collect::<Vec<_>>()
    };
    assert!(found("--rules none").is_empty());
    for options in ["--rules rdfs", "--rules owl2-rl"] {
        assert_eq!(found(options), ["a to b", "a to c", "a to d"], "{options}");
    }
}
#[test]
fn a_path_goes_through_names_for_one_thing() {
    let data = ":a :p :b . :b2 :p :c . :c :p :d . :b :id 1 . :b2 :id 1 .
        :id a owl:InverseFunctionalProperty . :d owl:sameAs :e . :e :p :f .";
    let rules = shape("sh:targetNode :a", "{ $this :to ?y } { $this :p+ ?y }");
    let folder = folder(data, &rules);
    let mut found = inferred(folder.path(), "--rules owl2-rl --same-as expanded");
    found.retain(|fact| fact.starts_with("a to"));
    let all = ["a to b", "a to b2", "a to c", "a to d", "a to e", "a to f"];
    assert_eq!(found, all.map(str::to_owned).into());
}
#[test]
fn a_not_waits_for_the_whole_path() {
    let data = ":a :next :b . :b :next :c . :c :next :d . :d a :Closed . :x :next :y .";
    let rules = [
        rule("A", "", "{ ?x :p ?y } { ?x :next ?y }"),
        ":S sh:targetSubjectsOf :next ; sh:rule :R . ".to_owned(),
        rule(
            "R",
            "; sh:layer 1",
            "{ $this :is :open } { FILTER NOT EXISTS { $this :p+ ?y . ?y a :Closed } }",
        ),
    ]
    .concat();
    let folder = folder(data, &rules);
    let mut found = inferred(folder.path(), "--rules none");
    found.retain(|fact| fact.ends_with("open"));
    assert_eq!(found, ["x is open".to_owned()].into());
}
#[test]
fn only_the_base_graph_is_read_if_the_query_says_so() {
    let rules = [
        rule("A", "", "{ ?x :p ?y } { ?x :q ?y }"),
        rule(
            "B",
            "",
            "{ :a :to ?y } { GRAPH <urn:graph:base> { :a :p* ?y } }",
        ),
        rule("C", "", "{ :a :all ?y } { :a :p+ ?y }"),
    ]
    .concat();
    assert_infers(
        ":a :p :b . :b :q :c .",
        &rules,
        &["a all b", "a all c", "a to a", "a to b", "b p c"],
    );
}
#[test]
fn temporary_facts_can_be_a_part_of_a_path() {
    let rules = [
        rule(
            "A",
            "; sh:layer 0",
            "{ ?x :step ?y . _:r rdf:reifies <<( ?x :step ?y )>> ; sh:tempTriple true } { ?x :p ?y }",
        ),
        rule("B", "; sh:layer 1", "{ ?x :to ?y } { ?x :step+ ?y }"),
    ]
    .concat();
    let folder = folder(":a :p :b . :b :p :c .", &rules);
    let found = inferred(folder.path(), "--rules none");
    let all = ["a to b", "a to c", "b to c"];
    assert_eq!(found, all.map(str::to_owned).into());
}
#[test]
fn a_node_expression_follows_a_path() {
    let values = |path: &str| {
        format!(
            ":S sh:targetNode :a ; sh:rule [ a sh:TripleRule ; sh:predicate :to ;
               sh:object [ shnex:pathValues {path} ] ] ,
             [ a sh:TripleRule ; sh:predicate :n ;
               sh:object [ shnex:count [ shnex:pathValues {path} ] ] ] ."
        )
    };
    let data = ":a :p :b . :b :p :c, :a . :c :q :d .";
    for (path, expected) in [
        (
            "[ sh:zeroOrMorePath :p ]",
            &["a to a", "a to b", "a to c"][..],
        ),
        ("( [ sh:oneOrMorePath :p ] :q )", &["a to d"]),
        (
            "[ sh:inversePath [ sh:oneOrMorePath :p ] ]",
            &["a to a", "a to b"],
        ),
    ] {
        let folder = folder(data, &values(path));
        let found = inferred(folder.path(), "--rules none");
        let (counts, nodes): (Vec<_>, Vec<_>) =
            found.into_iter().partition(|fact| fact.starts_with("a n "));
        assert_eq!(nodes, expected, "{path}");
        let count = format!("a n \"{}\"", expected.len());
        assert!(counts.len() == 1 || counts.is_empty(), "{counts:?}");
        assert!(
            counts.iter().all(|fact| fact.starts_with(&count)),
            "{counts:?}"
        );
    }
}
#[test]
fn a_path_that_becomes_no_rules_is_evaluated() {
    // The last one stands for more than 1,000 sequences of properties.
    let long = format!("({})+", ["(:p|:q)"; 10].join("/"));
    let data = ":a :p :b . :b :q :a , :c . :c :r :d .";
    for (path, expected) in [
        (":p|^:q", &["a to b", "c to b"][..]),
        ("(:p/:q)|:r", &["a to a", "a to c", "c to d"]),
        (
            "!(:to|^:to)",
            &["a to b", "b to a", "b to c", "c to b", "c to d", "d to c"],
        ),
        (long.as_str(), &["a to a", "a to c", "b to b"]),
    ] {
        let rules = rule("R", "", &format!("{{ ?x :to ?y }} {{ ?x {path} ?y }}"));
        let folder = folder(data, &rules);
        for options in ["--rules none", "--rules none --max-memory 1"] {
            let mut found = inferred(folder.path(), options);
            // `!` also matches the declarations of the prefixes.
            found.retain(|fact| !fact.contains("_:"));
            assert!(found.iter().eq(expected), "{path}: {found:?}");
        }
    }
}
#[test]
fn a_path_ends_at_the_limit_of_rounds() {
    // Each round leads one step further.
    let chain: String = (0..30).map(|n| format!(":n{n} :p :n{} .", n + 1)).collect();
    let folder = folder(&chain, &rule("R", "", "{ :a :to ?y } { :n0 :p+ ?y }"));
    let output = run(folder.path(), "--rules none --max-rounds 10");
    assert_ne!(output.status.code(), Some(0));
    assert!(errors(&output).contains("round"), "{}", errors(&output));
    assert_eq!(inferred(folder.path(), "--rules none").len(), 30);
}
