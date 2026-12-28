//! `SELECT` inside of a query, `DISTINCT` and `LIMIT`.
use super::drafts::{Asked, people};

fn iri(name: &str) -> Option<String> {
    Some(format!("<http://example.org/{name}>"))
}
/// The draft joins values with every pattern, also where a `SELECT` does not project them.
#[tokio::test]
async fn patterns_have_values_that_their_select_does_not_project() {
    for (pattern, places) in [
        ("$this a :C { SELECT ?v { $this :p ?v } }", &[0][..]),
        ("{ SELECT ?v { $this :p ?v } }", &[0]),
        ("{ SELECT ?v { { SELECT ?v { $this :p ?v } } } }", &[0]),
        (
            "{ SELECT ?v { OPTIONAL { $this :p ?v } FILTER(!BOUND(?v)) } }",
            &[1, 2],
        ),
        (
            "$this a :C OPTIONAL { SELECT ?v { $this :p ?v } } FILTER(!BOUND(?v))",
            &[1, 2],
        ),
        ("FILTER NOT EXISTS { SELECT ?v { $this :p ?v } }", &[1, 2]),
        ("{ SELECT ?v { ?v a :C FILTER(?v = $this) } }", &[0, 1, 2]),
        (
            "{ SELECT ?v { ?v :p ?w } } FILTER(BOUND($this))",
            &[0, 1, 2],
        ),
        (
            "{ SELECT $this { $this :p ?v } } FILTER(BOUND($this))",
            &[0],
        ),
        (
            "$this a :C { SELECT ?v { ?v :p ?w } } FILTER(?v = $this)",
            &[0],
        ),
        // The values are there before LIMIT counts.
        (
            "OPTIONAL { { SELECT $this ?v { $this :p ?v } LIMIT 1 } } FILTER(!BOUND(?v))",
            &[1, 2],
        ),
    ] {
        let query = format!("SELECT $this ?v {{ {pattern} }}");
        assert_eq!(people().places(&query).await, places, "{pattern}");
        assert_eq!(
            people().ask(&format!("ASK {{ {pattern} }}")).await,
            places,
            "{pattern}"
        );
    }
}
#[tokio::test]
async fn a_variable_that_is_not_projected_has_nothing_to_do_with_others() {
    let asked = Asked {
        data: ":a :p :b . :b :p :c . :x :q :a , :c .",
        starts: &[":x"],
        constants: &[],
    };
    let query = "SELECT ?v ?w { ?v :p ?w { SELECT ?v { ?v :p ?w . ?w :p :c } } }";
    let expected = [(0, vec![iri("a"), iri("b")])];
    assert_eq!(asked.select(query).await, expected);
    let query = "SELECT ?w { { SELECT ?v { ?v :p ?w } } }";
    assert_eq!(
        asked.select(query).await,
        [(0, vec![None]), (0, vec![None])]
    );
    // Values of `SELECT` have a column like others, and `$this` has its own value outside.
    let query = "SELECT $this ?n { $this :q :a { SELECT (STR($this) AS ?n) { $this :q :c } } }";
    let name = Some("\"http://example.org/x\"".to_owned());
    assert_eq!(asked.select(query).await, [(0, vec![iri("x"), name])]);
}
/// "μctx" goes to every part of the pattern (SPARQL 1.2, 18.6.2), so also into a `SELECT`.
#[tokio::test]
async fn an_exists_gives_its_values_to_a_select_in_it() {
    let asked = Asked {
        data: ":a :p :b . :b :p :c . :c :p 1 .",
        starts: &[":a", ":b", ":c"],
        constants: &[],
    };
    for (pattern, places) in [
        ("{ SELECT ?w { FILTER(?v = :c) } }", &[1][..]),
        ("{ SELECT ?w { ?v :p ?w FILTER(BOUND(?v)) } }", &[0, 1]),
        ("{ SELECT (1 AS ?one) { FILTER(isIRI(?v)) } }", &[0, 1]),
        // `?v` is no key, so it is `SAMPLE(?v)`, and all solutions of the group have the same one.
        (
            "{ SELECT $this (COUNT(?w) AS ?n) { ?z :p ?w } GROUP BY $this HAVING(?v = :c) }",
            &[1],
        ),
        // The same with the condition outside of the `SELECT`, as the docs recommend.
        ("{ { SELECT $this ?w { ?z :p ?w } } FILTER(?v = :c) }", &[1]),
        (
            "{ SELECT DISTINCT ?u { ?u :p ?any FILTER(?u = ?v) } }",
            &[0, 1],
        ),
    ] {
        let query = format!("SELECT ?v {{ $this :p ?v FILTER EXISTS {pattern} }}");
        assert_eq!(asked.places(&query).await, places, "{pattern}");
    }
}
#[tokio::test]
async fn distinct_and_limit_count_for_each_start() {
    let asked = Asked {
        data: ":a :p 1 , 2 ; :q 1 . :b :p 1 . :c :r :c .",
        starts: &[":a", ":b", ":a", ":c"],
        constants: &[],
    };
    for (query, places) in [
        ("SELECT ?v { $this :p|:q ?v }", &[0, 0, 0, 1, 2, 2, 2][..]),
        ("SELECT DISTINCT ?v { $this :p|:q ?v }", &[0, 0, 1, 2, 2]),
        ("SELECT DISTINCT ?none { $this :p|:q ?v }", &[0, 1, 2]),
        (
            "SELECT DISTINCT $this ?v { $this :p|:q ?v }",
            &[0, 0, 1, 2, 2],
        ),
        ("SELECT DISTINCT ?w { ?w :p ?v }", &[0, 0, 1, 1, 2, 2, 3, 3]),
        ("SELECT DISTINCT (?v > 0 AS ?w) { $this :p ?v }", &[0, 1, 2]),
        (
            "SELECT ?none { { SELECT DISTINCT ?v { $this :p|:q ?v } } }",
            &[0, 0, 1, 2, 2],
        ),
        (
            "SELECT ?v { { SELECT DISTINCT ?v ?w { $this ?w ?v } } }",
            &[0, 0, 0, 1, 2, 2, 2, 3],
        ),
        ("SELECT ?v { $this :p|:q ?v } LIMIT 2", &[0, 0, 1, 2, 2]),
        ("SELECT ?v { $this :p|:q ?v } LIMIT 0", &[]),
        ("SELECT ?v { $this :p|:q ?v } OFFSET 2", &[0, 2]),
        ("SELECT ?v { $this :p|:q ?v } LIMIT 1 OFFSET 1", &[0, 2]),
        (
            "SELECT DISTINCT ?v { $this :p|:q ?v } LIMIT 5 OFFSET 1",
            &[0, 2],
        ),
        ("SELECT ?w { ?w :p ?v } LIMIT 1", &[0, 1, 2, 3]),
        (
            "SELECT ?w { { SELECT ?w { ?w :p ?v } LIMIT 2 } } LIMIT 3",
            &[0, 0, 1, 1, 2, 2, 3, 3],
        ),
        ("SELECT REDUCED ?v { $this :r ?v }", &[3]),
    ] {
        assert_eq!(asked.places(query).await, places, "{query}");
    }
}
