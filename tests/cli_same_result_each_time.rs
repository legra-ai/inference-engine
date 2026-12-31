//! With one worker, the same command writes the same text each time. The terms of the shapes
//! once came into the dictionary in a random order. The order decided which of two equal
//! literals stood for both, and which findings the summary shows.
#![cfg(feature = "cli")]
#[allow(dead_code, reason = "it also has the results of checks")]
mod checked;
use checked::run;
use std::fmt::Write as _;

/// The facts and the messages of a run, which has to end well.
fn text(shapes: &str, data: &str, more: &str) -> [String; 2] {
    let arguments = format!(
        "data.ttl --shapes shapes.ttl --shapes-on inferred --emit inferred --no-metadata
         --workers 1 {more}"
    );
    let output = run(shapes, data, &arguments);
    let [facts, messages] =
        [output.stdout, output.stderr].map(|text| String::from_utf8(text).unwrap());
    assert!(messages.contains("shapes checked"), "{messages}");
    [facts, messages]
}
#[track_caller]
fn assert_same(shapes: &str, data: &str, more: &str) {
    let first = text(shapes, data, more);
    for _ in 0..7 {
        assert_eq!(text(shapes, data, more), first, "{more}");
    }
}

#[test]
fn the_summary_shows_the_same_findings() {
    let mut nodes = String::new();
    for number in 0..40 {
        write!(nodes, ":n{number} , ").unwrap();
    }
    let shapes =
        format!(":S sh:targetNode {nodes} :last ; sh:property [ sh:path :p ; sh:minCount 1 ] .");
    for profile in ["none", "rdfs", "owl2-rl"] {
        assert_same(&shapes, ":a :q :b .", &format!("--rules {profile}"));
    }
}
#[test]
fn equal_literals_of_the_shapes_have_the_same_effect() {
    let shape = |numbers: &str| {
        format!(
            ":S a sh:NodeShape ; sh:property [ sh:path :p ; sh:in ( {numbers} ) ] .
             :R a sh:SPARQLRule ; sh:construct
                 'CONSTRUCT {{ ?x <http://e.org/r> 1 }} WHERE {{ ?x <http://e.org/q> ?y }}' .
             :T sh:rule [ a sh:SPARQLRule ; sh:construct
                 'CONSTRUCT {{ $this a <http://e.org/C> }} WHERE {{ $this <http://e.org/q> 1.0 }}' ] ."
        )
    };
    for data in ["", ":a :q 1 .", ":a :q 01 ; :s 1.0 ."] {
        let mut results = Vec::new();
        for numbers in ["1.0 01 1 1.00", "1.00 1 01 1.0"] {
            assert_same(&shape(numbers), data, "--rules owl2-rl");
            results.push(text(&shape(numbers), data, "--rules owl2-rl"));
        }
        assert_eq!(results[0], results[1], "{data}");
    }
}
#[test]
fn literals_of_expressions_have_the_same_effect() {
    let mut shapes = String::new();
    for number in 0..12 {
        let one = format!("1.0{}", "0".repeat(number));
        writeln!(
            shapes,
            ":S{number} sh:targetNode :a ; sh:expression [
                 sparql:equals ( {one} [ shnex:pathValues :q ] ) ] ."
        )
        .unwrap();
    }
    assert_same(&shapes, ":a :q 1 ; :r 2 .", "--rules owl2-rl");
}
