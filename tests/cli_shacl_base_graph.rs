//! `GRAPH <urn:graph:base>` in the queries of SHACL rules: what the input states, without what
//! was inferred.
#![cfg(feature = "cli")]
use std::{path::Path, process::Command};

const NAMES: &str = "@prefix : <http://e.org/> . @prefix sh: <http://www.w3.org/ns/shacl#> . \
    @prefix owl: <http://www.w3.org/2002/07/owl#> . \
    @prefix xsd: <http://www.w3.org/2001/XMLSchema#> . \
    :Names sh:declare [ sh:prefix \"\" ; sh:namespace \"http://e.org/\"^^xsd:anyURI ] . ";
/// `:p` holds between more nodes when the rules have run.
const GROWS: &str = ":Grows a sh:SPARQLRule ; sh:prefixes :Names ; \
    sh:construct \"CONSTRUCT { ?x :p ?z } { ?x :p ?y . ?y :p ?z }\" . ";
const DATA: &str = ":a :p :b . :b :p :c . :c :p :d .";

/// The objects of `:new`, with their subjects, after the rules ran.
fn made(data: &str, shape: &str, query: &str, options: &str) -> Vec<String> {
    let folder = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(folder.path().join(name), text).unwrap();
    write("data.ttl", &format!("{NAMES} {data}"));
    let rule = format!(
        "{NAMES} {GROWS} {shape} :R a sh:SPARQLRule ; sh:prefixes :Names ; sh:layer 1 ;
         sh:construct \"\"\"CONSTRUCT {query}\"\"\" ."
    );
    write("rules.ttl", &rule);
    let output = run(folder.path(), options);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{query}: {errors}");
    let text = std::str::from_utf8(&output.stdout).unwrap();
    let facts = text
        .lines()
        .filter(|line| line.contains("<http://e.org/new>"));
    let mut facts: Vec<_> = facts
        .map(|line| {
            let line = line.replace("<http://e.org/", "").replace(['>', '.'], "");
            line.trim_end().replace(" new ", " ")
        })
        .collect();
    facts.sort();
    facts
}
fn run(folder: &Path, options: &str) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_inference-engine"));
    command.current_dir(folder);
    command.args("data.ttl --shapes rules.ttl".split(' '));
    let options = match options.contains("--rules") {
        true => options.to_owned(),
        false => format!("--rules none {options}"),
    };
    command.args(options.split_whitespace()).output().unwrap()
}
const SHAPE: &str = ":S sh:targetNode :a ; sh:rule :R .";

#[test]
fn a_part_of_a_query_reads_only_what_is_stated() {
    let base = "GRAPH <urn:graph:base>";
    for (query, expected) in [
        // The whole pattern, with parts that become no other rules.
        (
            format!("{{ $this :new ?z }} {{ {base} {{ $this :p ?y OPTIONAL {{ ?y :p ?z }} }} }}"),
            &["a c"][..],
        ),
        // In front of and behind other patterns.
        (
            format!("{{ $this :new ?z }} {{ {base} {{ $this :p ?y }} ?y :p ?z }}"),
            &["a c", "a d"],
        ),
        (
            format!("{{ $this :new ?z }} {{ $this :p ?y . {base} {{ ?y :p ?z }} }}"),
            &["a c", "a d"],
        ),
        (
            format!(
                "{{ $this :new ?y }} {{ $this :p ?y FILTER EXISTS {{ {base} {{ $this :p ?y }} }} }}"
            ),
            &["a b"],
        ),
        // Whatever stands in it, reads the same.
        (
            format!(
                "{{ $this :new ?y }} {{ ?y :p ?any {base} {{ $this :p ?y FILTER NOT EXISTS {{ $this :p :c }} }} }}"
            ),
            &["a b"],
        ),
        (
            format!(
                "{{ $this :new ?y }} {{ $this :p :d {base} {{ {{ SELECT * {{ $this :p ?y }} }} }} }}"
            ),
            &["a b"],
        ),
        (
            format!("{{ $this :new ?y }} {{ $this :p :d {base} {{ {base} {{ $this :p ?y }} }} }}"),
            &["a b"],
        ),
        (
            format!(
                "{{ $this :new ?y }} {{ $this :p :d {base} {{ {{ $this :p ?y }} UNION {{ ?y :p :d }} }} }}"
            ),
            &["a b", "a c"],
        ),
        (
            format!("{{ $this :new ?y }} {{ $this :p :d {base} {{ $this (:p/:p)* ?y }} }}"),
            &["a a", "a c"],
        ),
        // Its variables belong to what is around it.
        (
            format!(
                "{{ $this :new ?y }} {{ $this :p :d {{ SELECT * {{ {base} {{ $this :p ?y }} }} }} }}"
            ),
            &["a b"],
        ),
        (
            format!(
                "{{ $this :new ?n }} {{ {{ SELECT $this (COUNT(DISTINCT *) AS ?n) {{ $this :p ?y {base} {{ ?z :p [] }} }} GROUP BY $this }} }}"
            ),
            &["a \"9\"^^<http://wwww3org/2001/XMLSchema#integer"],
        ),
        // It has a solution also without a pattern.
        (
            format!("{{ $this :new 1 }} {{ $this :p :d {base} {{ }} }}"),
            &["a \"1\"^^<http://wwww3org/2001/XMLSchema#integer"],
        ),
    ] {
        for options in ["", "--max-memory 1"] {
            assert_eq!(made(DATA, SHAPE, &query, options), expected, "{query}");
        }
    }
}
#[test]
fn a_rule_without_a_shape_can_take_away_what_is_stated() {
    let query = "{ ?x :new ?y } { ?x :p ?y MINUS { GRAPH <urn:graph:base> { ?x :p ?y } } }";
    assert_eq!(made(DATA, "", query, ""), ["a c", "a d", "b d"]);
}
/// Such a rule needs no other layer: whatever it infers, the part has the same solutions.
#[test]
fn a_rule_can_infer_the_property_that_the_part_reads() {
    let part = "{ GRAPH <urn:graph:base> { ?z :p ?x } }";
    let steps = "?x :p ?y . ?y :p ?z";
    // Four rounds. With all facts in the part, or without it, there are other results.
    let data = ":a :p :b . :b :p :c . :c :p :d . :d :p :b , :e . :e :p :f . :f :p :c .";
    let expected = "ac ad ae af bb be bf cc ce dd df eb ec ee fb fd ff";
    for (pattern, expected) in [
        (format!("{steps} MINUS {part}"), expected),
        (format!("{steps} FILTER NOT EXISTS {part}"), expected),
        // The store evaluates the same.
        (
            format!("{steps} OPTIONAL {{ ?x :none ?n }} FILTER NOT EXISTS {part}"),
            expected,
        ),
        // The other way round of each stated fact.
        (format!("?z :p ?x MINUS {part}"), ""),
        (
            "?z :p ?x MINUS { GRAPH <urn:graph:base> { ?x :p ?z } }".to_owned(),
            "ba bd cb cf dc ed fe",
        ),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let rule = format!(
            ":R a sh:SPARQLRule ; sh:prefixes :Names ;
             sh:construct \"CONSTRUCT {{ ?x :p ?z }} {{ {pattern} }}\" ."
        );
        for (name, text) in [("data.ttl", data), ("rules.ttl", &rule)] {
            std::fs::write(folder.path().join(name), format!("{NAMES} {text}")).unwrap();
        }
        for options in [
            "--rules none",
            "--rules none --max-memory 1",
            "--rules rdfs",
        ] {
            let output = run(
                folder.path(),
                &format!("{options} --emit inferred --no-metadata"),
            );
            let errors = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{pattern}: {errors}");
            let text = std::str::from_utf8(&output.stdout).unwrap();
            let facts = text.lines().filter_map(|line| {
                let (subject, object) = line.split_once(" <http://e.org/p> ")?;
                let name = |term: &str| term.replace("<http://e.org/", "").replace("> .", "");
                Some(name(subject).replace('>', "") + &name(object))
            });
            let mut facts: Vec<_> = facts.collect();
            facts.sort();
            assert_eq!(facts.join(" "), expected, "{pattern} {options}");
        }
    }
}
#[test]
fn equal_terms_have_one_name_in_it_too() {
    let data = ":a :p :b . :b owl:sameAs :e . :e :q :c .";
    let query = "{ $this :new ?z } { $this :p ?y GRAPH <urn:graph:base> { ?y :q ?z } }";
    let options = "--rules owl-equality";
    assert_eq!(made(data, SHAPE, query, options), ["a c"]);
}
#[test]
fn only_this_graph_of_a_rule_has_a_name() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("data.ttl"), format!("{NAMES} {DATA}")).unwrap();
    let rule = |graph: &str| {
        format!(
            ":R a sh:SPARQLRule ; sh:prefixes :Names ;
             sh:construct \"CONSTRUCT {{ ?x :new ?y }} {{ GRAPH {graph} {{ ?x :p ?y }} }}\" ."
        )
    };
    for graph in ["?g", ":other"] {
        let text = format!("{NAMES} {}", rule(graph));
        std::fs::write(folder.path().join("rules.ttl"), text).unwrap();
        let output = run(folder.path(), "");
        assert_eq!(output.status.code(), Some(2));
        let errors = String::from_utf8(output.stderr).unwrap();
        let reason = "GRAPH, but for GRAPH <urn:graph:base>, is not supported yet";
        assert!(errors.contains(reason), "{errors}");
    }
}
/// SHACL has no name for the data in the queries of shapes.
#[test]
fn queries_of_shapes_have_no_base_graph() {
    let folder = tempfile::tempdir().unwrap();
    let shape = ":S a sh:NodeShape ; sh:targetNode :a ; sh:sparql [ sh:prefixes :Names ; \
        sh:select \"SELECT $this { GRAPH <urn:graph:base> { $this :p ?y } }\" ] .";
    for (name, text) in [("data.ttl", DATA), ("rules.ttl", shape)] {
        std::fs::write(folder.path().join(name), format!("{NAMES} {text}")).unwrap();
    }
    let output = run(folder.path(), "");
    assert_eq!(output.status.code(), Some(2));
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(errors.contains("GRAPH is not supported yet"), "{errors}");
}
