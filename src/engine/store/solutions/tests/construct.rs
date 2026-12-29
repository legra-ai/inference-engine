//! `CONSTRUCT`, and what new blank nodes belong to.
use super::{
    Data, drafts::Asked, generated_construct::without_labels, prepared_rule, tight, triples,
};
use crate::engine::Settings;
use std::collections::BTreeSet;

const DATA: &str = ":a :p 1 , 2 ; :q 1 . :b :p 1 . :c :s :d .";

fn asked<'q>(data: &'q str, starts: &'q [&'q str]) -> Asked<'q> {
    Asked {
        data,
        starts,
        constants: &[],
    }
}
type Triples = BTreeSet<[String; 3]>;

impl Asked<'_> {
    /// The same with much memory and with little.
    async fn construct(&self, query: &str, rule: usize) -> Triples {
        let plan = prepared_rule(query, &self.prebound(), rule).unwrap();
        let mut found = Vec::new();
        for settings in [Settings::default(), tight()] {
            let data = Data::load(settings, &triples(self.data)).await;
            let triples = data.construct(&plan, 1, &self.values()).await;
            found.push(triples.into_iter().map(|(_, triple)| triple).collect());
        }
        // The labels, too.
        assert_eq!(found[0], found[1], "{query}");
        found.remove(0)
    }
    /// How many blank nodes are the subject of the triples.
    async fn nodes(&self, query: &str) -> usize {
        let found = self.construct(query, 0).await.into_iter();
        let nodes = found.map(|[subject, ..]| subject);
        let nodes: BTreeSet<_> = nodes.filter(|node| node.starts_with("_:")).collect();
        nodes.len()
    }
}
/// The triples in short.
async fn check(query: &str, expected: &[&str]) {
    let short = |line: String| {
        let line = line.replace("http://example.org/", ":");
        let line = line.replace("^^<http://www.w3.org/2001/XMLSchema#integer>", "");
        line.replace(['<', '>', '"'], "")
    };
    let asked = asked(DATA, &[":a", ":b", ":absent"]);
    let found: Vec<_> = without_labels(&asked.construct(query, 0).await)
        .into_iter()
        .map(short)
        .collect();
    assert_eq!(found, expected, "{query}");
}
#[tokio::test]
async fn a_template_leaves_out_what_is_no_triple() {
    for (query, expected) in [
        // Once each, whatever has it.
        (
            "CONSTRUCT { ?v :of $this . ?v :v ?v . $this :n ?v } { $this :p ?v }",
            &[":a :n 1", ":a :n 2", ":b :n 1"][..],
        ),
        (
            "CONSTRUCT { $this :n 1 . :x :y ?none } { OPTIONAL { $this :p ?v } }",
            &[":a :n 1", ":absent :n 1", ":b :n 1"],
        ),
        ("CONSTRUCT { :x :y :z } { }", &[":x :y :z"]),
        ("CONSTRUCT { :x :y :z } { $this :none ?x }", &[]),
        ("CONSTRUCT { } { }", &[]),
        ("CONSTRUCT { $this ?v :z } { $this :p ?v }", &[]),
        ("CONSTRUCT { $this ?p :z } { $this ?p 2 }", &[":a :p :z"]),
        (
            "CONSTRUCT { :x :says <<( $this :p ?v )>> , <<( ?v :p 1 )>> } { $this :p ?v }",
            &[
                ":x :says ( :a :p 1 )",
                ":x :says ( :a :p 2 )",
                ":x :says ( :b :p 1 )",
            ],
        ),
        ("CONSTRUCT WHERE { $this :q ?v }", &[":a :q 1"]),
        // `$this` has its value, also where the solutions dropped it.
        (
            "CONSTRUCT { $this :n ?v } { $this :p ?v } GROUP BY ?v",
            &[":a :n 1", ":a :n 2", ":b :n 1"],
        ),
        (
            "CONSTRUCT { $this :n ?v } { { SELECT ?v { $this :p ?v } } }",
            &[":a :n 1", ":a :n 2", ":b :n 1"],
        ),
        // The solutions that are left, for each start.
        (
            "CONSTRUCT { $this :n ?v } { $this :p ?v } ORDER BY DESC(?v) LIMIT 1",
            &[":a :n 2", ":b :n 1"],
        ),
        (
            "CONSTRUCT { $this :n ?n } { $this :p ?v } GROUP BY $this HAVING (COUNT(*) > 1) \
             VALUES ?n { 7 }",
            &[":a :n 7"],
        ),
    ] {
        check(query, expected).await;
    }
}
#[tokio::test]
async fn each_solution_has_blank_nodes_of_its_own() {
    let starts = [":a", ":b", ":c", ":a"];
    for (query, expected) in [
        ("CONSTRUCT { [] :v ?v } { $this :p ?v }", 3),
        // Also where they differ in something else, or not at all.
        ("CONSTRUCT { [] :v 1 } { $this :p ?v }", 3),
        ("CONSTRUCT { [] :v 1 } { $this :p|:q ?v }", 4),
        ("CONSTRUCT { [] :v 1 } { $this :p|:p ?v }", 6),
        ("CONSTRUCT { [] :v 1 } { $this :p [] }", 3),
        (
            "CONSTRUCT { [] :v ?w } { { $this :p ?v } UNION { $this :p ?w } }",
            3,
        ),
        // The same value for another variable.
        (
            "CONSTRUCT { [] :v 1 } { { $this :p ?v } UNION { $this :p ?w } }",
            6,
        ),
        // Equal ones that something else in the query tells apart.
        (
            "CONSTRUCT { ?n :v 1 } { $this :p|:p ?v BIND(IF(false, BNODE(), 1) AS ?w) \
             $this :p ?x BIND(BNODE() AS ?n) }",
            10,
        ),
        // Two in each.
        ("CONSTRUCT { [] :v 1 . [] :v 1 } { $this :p ?v }", 6),
        ("CONSTRUCT { _:x :v 1 . _:x :v 2 } { $this :p ?v }", 3),
        // The label in the pattern is another node.
        ("CONSTRUCT { _:x :v ?v } { _:x :s ?v }", 3),
        // A start has its own ones, even if the solutions do not have its value.
        ("CONSTRUCT { [] :v ?v } { { SELECT ?v { ?x :s ?v } } }", 3),
        (
            "CONSTRUCT { ?n :v 1 } { $this :p ?v BIND(BNODE() AS ?n) }",
            3,
        ),
        (
            "CONSTRUCT { ?n :v 1 } { $this :p|:p ?v BIND(BNODE() AS ?n) }",
            6,
        ),
        (
            "CONSTRUCT { ?n :v 1 } { BIND(BNODE() AS ?n) $this :p ?v }",
            2,
        ),
        (
            "CONSTRUCT { ?n :v 1 } { $this :p ?v OPTIONAL { BIND(BNODE() AS ?n) } }",
            2,
        ),
        (
            "CONSTRUCT { ?n :v 1 } { { SELECT (BNODE() AS ?n) { ?x :s ?v } } }",
            3,
        ),
        (
            "CONSTRUCT { ?n :v 1 } { $this :p ?v BIND(BNODE() AS ?n) FILTER(?n = BNODE()) }",
            0,
        ),
        (
            "CONSTRUCT { ?n :v 1 } { $this :p ?v BIND(BNODE() AS ?n) \
             FILTER EXISTS { BIND(BNODE() AS ?m) FILTER(?m != ?n) } }",
            3,
        ),
        (
            "CONSTRUCT { ?n :v 1 } { $this :p ?v } GROUP BY (IF(?v = 1, BNODE(), 2) AS ?n)",
            2,
        ),
    ] {
        assert_eq!(asked(DATA, &starts).nodes(query).await, expected, "{query}");
    }
}
/// A rule runs again when there is more, and may not make other nodes for what it had.
#[tokio::test]
async fn solutions_have_the_same_blank_nodes_when_a_query_runs_again() {
    let more = format!(":0 :p 0 . {DATA} :a :p 0 ; :q 2 . :d :p 1 .");
    for query in [
        "CONSTRUCT { [] :v ?v } { $this :p ?v }",
        "CONSTRUCT { [] :v 1 } { $this :p|:q ?v }",
        "CONSTRUCT { ?n :v ?v } { $this :p|:q ?v BIND(BNODE() AS ?n) }",
        "CONSTRUCT { ?n :v ?v } { $this ?p ?v BIND(BNODE() AS ?n) }",
        "CONSTRUCT { [] :v ?n } { { SELECT $this (COUNT(*) AS ?n) { $this :p [] } GROUP BY $this } }",
    ] {
        let before = asked(DATA, &[":b", ":a"]).construct(query, 3).await;
        let after = asked(&more, &[":0", ":a", ":b"]).construct(query, 3).await;
        assert!(after.len() > before.len(), "{query}");
        if !query.contains("COUNT") {
            assert!(before.is_subset(&after), "{query}\n{before:?}\n{after:?}");
        }
        let other = asked(DATA, &[":b", ":a"]).construct(query, 4).await;
        assert!(other.is_disjoint(&before), "{query}");
        assert_eq!(without_labels(&other), without_labels(&before));
    }
}
/// Another value of an `OPTIONAL` is another solution.
#[tokio::test]
async fn a_solution_with_one_more_value_has_another_blank_node() {
    let query = "CONSTRUCT { [] :v ?v } { $this :p ?v OPTIONAL { $this :q ?w } }";
    let before = asked(DATA, &[":b"]).construct(query, 0).await;
    let more = format!("{DATA} :b :q 1 .");
    let after = asked(&more, &[":b"]).construct(query, 0).await;
    assert_eq!((before.len(), after.len()), (1, 1));
    assert!(before.is_disjoint(&after));
}
#[tokio::test]
async fn many_equal_solutions_have_blank_nodes_of_their_own() {
    let data: String = (0..5000).map(|n| format!(":a :p {n} .")).collect();
    let asked = asked(&data, &[":a", ":b"]);
    for query in [
        "CONSTRUCT { [] :v 1 } { { SELECT $this { $this :p ?v } } }",
        "CONSTRUCT { ?n :v 1 } { { SELECT $this { $this :p ?v } } BIND(BNODE() AS ?n) }",
    ] {
        assert_eq!(asked.nodes(query).await, 5000, "{query}");
    }
}
