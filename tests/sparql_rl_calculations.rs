//! `FILTER` and `SET` in rule files, alone and together with named rules.
#![cfg(feature = "cli")]
mod sparql_rl_command_support;
use sparql_rl_command_support::{Scene, about, set};
use std::fmt::Write as _;

const DATA: &str = ":a :age 05 ; :limit 5 ; :twice 010 .
    :b :age 7 ; :limit 'x' . :c :age 9 ; :twice 18 .";
const RULES: &str = "
    RULE { ?s :double ?d } WHERE { ?s :age ?a SET(?d := ?a * 2) }
    RULE { ?s :meets ?s } WHERE { ?s :age ?a SET(?d := ?a + ?a) ?s :twice ?d }
    RULE { ?s :lacks ?s } WHERE { ?s :age ?a SET(?d := ?a + ?a) NOT { ?s :twice ?d } }
    RULE { ?s :reaches ?s } WHERE { ?s :age ?a ; :limit ?l FILTER(?a >= ?l) }
    RULE { ?s :below ?s } WHERE { ?s :age ?a NOT { ?s :limit ?l FILTER(?l <= ?a) } }";

fn scene() -> Scene {
    Scene::new(&[("d.ttl", DATA), ("r.srl", RULES)])
}

#[test]
fn a_calculated_value_is_the_same_term_or_another_one() {
    let found = scene().facts(&["--rules", "r.srl", "--emit", "inferred", "d.ttl"]);
    assert_eq!(
        found,
        set([
            ":a :double \"10\"",
            ":b :double \"14\"",
            ":c :double \"18\"",
            // The data has 010, which is another term than 10.
            ":c :meets :c",
            ":a :lacks :a",
            ":b :lacks :b",
            ":a :reaches :a",
            // A comparison of a text with a number has no value, so nothing matches.
            ":b :below :b",
            ":c :below :c",
        ])
    );
}
/// The value counts at once: for a pattern after the `SET`, and for a `NOT`.
#[test]
fn with_equality_a_calculated_value_is_the_one_of_the_data() {
    let scene = scene();
    for rules in ["owl-equality,r.srl", "owl2-rl,r.srl"] {
        let found = scene.facts(&["--rules", rules, "--emit", "inferred", "d.ttl"]);
        assert_eq!(
            about(&found, ":meets"),
            set([":a :meets :a", ":c :meets :c"])
        );
        assert_eq!(about(&found, ":lacks"), set([":b :lacks :b"]));
        assert_eq!(about(&found, ":double").len(), 3, "{found:?}");
    }
}
/// The calculated `1` is new, and equals a `01` that another rule makes later.
#[test]
fn calculated_values_can_equal_each_other() {
    let scene = Scene::new(&[
        ("d.ttl", ":x :n 0 ; :t '01' ."),
        (
            "r.srl",
            "RULE { ?x :one ?v } WHERE { ?x :n ?n SET(?v := ?n + 1) }
            RULE { ?x :one ?v } WHERE { ?x :t ?t SET(?v := STRDT(?t, xsd:integer)) }",
        ),
    ]);
    let apart = scene.facts(&["--rules", "r.srl", "--emit", "inferred", "d.ttl"]);
    assert_eq!(apart, set([":x :one \"1\"", ":x :one \"01\""]));
    let arguments = [
        "--rules",
        "owl-equality,r.srl",
        "--emit",
        "inferred",
        "d.ttl",
    ];
    let together = scene.facts(&arguments);
    assert_eq!(about(&together, ":one").len(), 1, "{together:?}");
}
/// The rules of a named set read what a file calculates, and the other way round.
#[test]
fn named_rules_and_calculations_have_one_fixpoint() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":Child rdfs:subClassOf :Person . :kim a :Child . :label rdfs:subPropertyOf :says .
            :says rdfs:range xsd:string .",
        ),
        (
            "r.srl",
            "RULE { ?x :label ?t } WHERE {
                ?x a :Person SET(?t := CONCAT('person ', STRAFTER(STR(?x), '.org/'))) }
            RULE { ?x :length ?n } WHERE { ?x :says ?t SET(?n := STRLEN(?t)) }",
        ),
    ]);
    for rules in ["rdfs,r.srl", "owl2-rl,r.srl"] {
        let found = scene.facts(&["--rules", rules, "d.ttl"]);
        for fact in [":kim :says \"person kim\"", ":kim :length \"10\""] {
            assert!(found.contains(fact), "{rules}: {fact}: {found:?}");
        }
    }
}
/// Terms can be equal, and then have one text in every calculation.
#[test]
fn a_filter_accepts_each_name_of_a_term() {
    let scene = Scene::new(&[
        ("d.ttl", ":b owl:sameAs :a . :b :p :c . :x :p :d ."),
        (
            "r.srl",
            "RULE { ?o :ok ?o } WHERE { ?s :p ?o FILTER(?s IN (:a, :z)) }",
        ),
    ]);
    let found = scene.facts(&["--rules", "owl-equality,r.srl", "d.ttl"]);
    assert_eq!(about(&found, ":ok"), set([":c :ok :c"]));
}
#[test]
fn a_calculated_literal_can_be_looked_up_in_a_triple_term() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":x :says <<( :a :n 2 )>> . :y :says <<( :a :n 3 )>> .",
        ),
        (
            "r.srl",
            "RULE { ?x :right ?x } WHERE { ?x :says ?t
                FILTER(isTRIPLE(?t) && ?t = <<( :a :n 2.0 )>>) }
            RULE { ?x :object ?o } WHERE { ?x :says ?t SET(?o := OBJECT(?t)) }",
        ),
    ]);
    let found = scene.facts(&["--rules", "r.srl", "--emit", "inferred", "d.ttl"]);
    let expected = [":x :right :x", ":x :object \"2\"", ":y :object \"3\""];
    assert_eq!(found, set(expected));
}
/// What is inside a `NOT` can read each variable of the rule before it.
#[test]
fn a_condition_in_a_not_reads_the_outer_variables() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":a :p 1, 5 ; :q 3 ; :r 4 . :b :p 2 ; :q 9 ; :r 1 .
            :c :p 8 ; :q 1 ; :r 2 .",
        ),
        (
            "r.srl",
            "RULE { ?s :ok ?p } WHERE {
                ?s :p ?p ; :q ?q ; :r ?r SET(?sum := ?q + ?r)
                NOT { ?s :r ?x FILTER(?p > ?sum || ?x > ?q + ?p) }
                NOT { ?t :p ?y FILTER(?y + ?p = ?sum && ?t != ?s) }
            }",
        ),
    ]);
    // The sums are 7 for :a, 10 for :b and 3 for :c, whose 8 is more. And 2 + 5 is 7, and
    // 8 + 2 is 10.
    let found = scene.facts(&["--rules", "r.srl", "--emit", "inferred", "d.ttl"]);
    assert_eq!(found, set([":a :ok \"1\""]));
}
/// More matches than are calculated together, with little memory.
#[test]
fn many_matches_are_calculated_in_groups() {
    const COUNT: u32 = 20_000;
    let mut data = String::new();
    for n in 0..COUNT {
        writeln!(data, ":s{n} :n {n} .").unwrap();
    }
    let scene = Scene::new(&[
        ("d.ttl", &data),
        (
            "r.srl",
            "RULE { ?s :next ?m } WHERE { ?s :n ?n FILTER(?n < 15000) SET(?m := ?n + 1) }
            RULE { ?s :before ?o } WHERE { ?s :next ?m . ?o :n ?m }",
        ),
    ]);
    for memory in [&[][..], &["--max-memory", "64"]] {
        let arguments = ["--rules", "r.srl", "--emit", "inferred", "d.ttl"];
        let found = scene.facts(&[memory, &arguments].concat());
        assert_eq!(about(&found, ":next").len(), 15_000);
        assert_eq!(about(&found, ":before").len(), 15_000);
        assert!(found.contains(":s41 :before :s42"));
        assert!(found.contains(":s41 :next \"42\""));
    }
}
#[test]
fn a_pattern_that_cannot_be_used_is_refused_before_the_run() {
    let rule = "RULE { ?x :ok ?x } WHERE { ?x :p ?y FILTER(REGEX(?y, '(')) }";
    let scene = Scene::new(&[("d.ttl", ":a :p 'b' ."), ("r.srl", rule)]);
    let error = scene.refusal(&["--rules", "r.srl", "d.ttl"]);
    assert!(error.contains("r.srl") && error.contains("line"), "{error}");
}
/// The `07` of another graph is not a spelling that this one has.
#[test]
fn a_calculated_value_is_not_written_as_in_another_graph() {
    let scene = Scene::new(&[
        (
            "d.trig",
            ":g { :a :p 07 } :h { :b :q 3 ; :r 4 } :i { :c :q 3 ; :r 4 ; :p 007 }",
        ),
        (
            "r.srl",
            "RULE { ?s :sum ?z } WHERE { ?s :q ?x ; :r ?y SET(?z := ?x + ?y) }
            RULE { ?s :lacks ?s } WHERE { ?s :q ?x ; :r ?y SET(?z := ?x + ?y) NOT { ?s :p ?z } }",
        ),
    ]);
    let found = scene.facts(&[
        "--rules",
        "owl-equality,r.srl",
        "--emit",
        "inferred",
        "d.trig",
    ]);
    assert!(found.contains(":b :sum \"7\" :h"), "{found:?}");
    assert_eq!(about(&found, ":lacks"), set([":b :lacks :b :h"]));
}
/// Such a literal has no value, and a graph with it has no meaning in RDFS.
#[test]
fn a_calculated_literal_can_be_invalid() {
    let rule = "RULE { ?s :made ?v } WHERE { ?s :p ?t SET(?v := STRDT(?t, xsd:integer)) }";
    let scene = Scene::new(&[("d.ttl", ":a :p 'x' ."), ("r.srl", rule)]);
    for rules in ["r.srl", "owl-equality,r.srl", "rdfs,r.srl", "owl2-rl,r.srl"] {
        let found = scene.facts(&["--rules", rules, "d.ttl"]);
        assert!(found.contains(":a :made \"x\""), "{rules}: {found:?}");
    }
}
/// The nodes with a type, without their labels.
fn nodes(facts: &std::collections::BTreeSet<String>, kind: &str) -> usize {
    let kind = format!(" rdf:type {kind}");
    let nodes = facts.iter().filter(|fact| fact.contains(&kind));
    nodes
        .inspect(|fact| assert!(fact.starts_with("_:rule"), "{fact}"))
        .count()
}
/// Each solution has a node of its own, which all triples of the head share.
#[test]
fn a_blank_node_in_a_head_is_new_for_each_solution() {
    let scene = Scene::new(&[
        (
            "d.trig",
            ":a :uses :l, :m . :b :uses :l . :g { :a :uses :l } :h { :a :uses :l }",
        ),
        (
            "r.srl",
            "RULE { _:n a :Use ; :by ?x . ?x :through _:n } WHERE { ?x :uses/^:uses ?y }
            RULE { [] a :Single ; :of ?x } WHERE { ?x :uses :l }
            RULE { ?n a :Made ; :same ?m . ?m a :Made } WHERE {
                ?x :uses :m SET(?n := BNODE()) SET(?m := BNODE()) }",
        ),
    ]);
    for rules in ["r.srl", "owl-equality,r.srl", "owl2-rl,r.srl"] {
        for memory in [&[][..], &["--max-memory", "1"]] {
            let arguments = ["--rules", rules, "--emit", "inferred", "d.trig"];
            let arguments = [memory, &arguments].concat();
            let found = scene.facts(&arguments);
            // a-l-a, a-l-b, a-m-a, b-l-b and b-l-a, and one in each other graph.
            assert_eq!(nodes(&found, ":Use"), 5 + 2, "{found:?}");
            assert_eq!(nodes(&found, ":Single"), 2 + 2);
            assert_eq!(nodes(&found, ":Made"), 2);
            for fact in found.iter().filter(|fact| fact.contains(" :through _:")) {
                let node = fact.split(' ').nth(2).unwrap();
                assert!(
                    found
                        .iter()
                        .any(|f| f.starts_with(node) && f.contains(":Use"))
                );
            }
            // The labels of the graphs differ, and each run gives the same ones.
            let labels = found
                .iter()
                .filter(|fact| fact.contains(" rdf:type :Single"));
            let labels: std::collections::BTreeSet<_> =
                labels.map(|fact| fact.split(' ').next().unwrap()).collect();
            assert_eq!(labels.len(), 4);
            assert_eq!(found, scene.facts(&arguments));
        }
    }
}
