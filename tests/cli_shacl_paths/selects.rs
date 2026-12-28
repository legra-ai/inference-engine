//! A `NOT` with a path that starts at a value from a `SELECT` inside of the query.
use super::{assert_infers, rule};

/// A part that puts the evaluation of the store in the place of rules, and changes nothing else.
const STORE: &str = "OPTIONAL { ?none :none ?no }";
const SELECTS: [&str; 3] = [
    "{ SELECT DISTINCT ?s { ?s a :C } }",
    "{ SELECT ?s (COUNT(?o) AS ?n) { ?s a :C ; a ?o } GROUP BY ?s }",
    "{ SELECT DISTINCT ?s { ?s :v ?v } } ?s a :C",
];
const DATA: &str = ":a a :C ; :v 1 ; :p :b . :b :p :c . :d a :C ; :v 2 ; :q :a .";

#[test]
fn a_not_waits_for_a_path_that_starts_at_a_key() {
    for select in SELECTS {
        for (inside, expected) in [
            ("?s :p+ ?z", &["d is out"][..]),
            ("?s :p* ?z", &[]),
            ("?s :p? ?z", &[]),
            ("?s :p* ?z . ?z :p ?y", &["d is out"]),
            ("?s :p+ ?z . ?z :p+ ?y", &["d is out"]),
            ("?s (:p*/:q)+ ?z", &["a is out"]),
            ("?s :p* ?z FILTER (?z != ?s)", &["d is out"]),
            // These are no rules, and must not become wrong ones.
            ("{ ?s :p+ ?z . ?z :p ?y } UNION { ?s :q+ ?z }", &[]),
            ("?s :p+ ?z FILTER NOT EXISTS { ?z :p+ ?y }", &["d is out"]),
            (
                "?s :p+ ?z OPTIONAL { ?z :p+ ?y } FILTER (!BOUND(?y))",
                &["d is out"],
            ),
            ("{ SELECT DISTINCT ?s { ?s :p+ ?z } }", &["d is out"]),
        ] {
            for more in ["", STORE] {
                let query = format!(
                    "{{ ?s :is :out }} {{ {select} FILTER NOT EXISTS {{ {inside} }} {more} }}"
                );
                assert_infers(DATA, &rule("R", "", &query), expected);
            }
        }
        let inside = "GRAPH <urn:graph:base> { ?s :p+ ?z }";
        for more in ["", STORE] {
            let query =
                format!("{{ ?s :is :out }} {{ {select} FILTER NOT EXISTS {{ {inside} }} {more} }}");
            assert_infers(DATA, &rule("R", "", &query), &["d is out"]);
        }
    }
}
#[test]
fn a_not_reads_the_paths_of_the_groups_of_now() {
    // Each round makes one more node an instance, so the groups change.
    let data = ":a :next :b ; a :C . :b :next :c ; :p :a . :c :next :d . :d :p :c .";
    let grow = rule("Grow", "", "{ ?y a :C } { ?x a :C ; :next ?y }");
    let select = "{ SELECT ?s (COUNT(?t) AS ?n) { ?s a :C , ?t } GROUP BY ?s }";
    for more in ["", STORE] {
        let query =
            format!("{{ ?s :is :out }} {{ {select} FILTER NOT EXISTS {{ ?s :p+ ?z }} {more} }}");
        let expected = ["a is out", "c is out"];
        let rules = |rest| grow.clone() + &rule("R", rest, &query);
        for rest in ["", "; sh:order 1", "; sh:layer 1"] {
            assert_infers(data, &rules(rest), &expected);
        }
    }
}
