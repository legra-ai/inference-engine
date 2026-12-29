//! A filter is tested as early as possible, and gives what it gives at the end of its group.
use super::{Data, node, prepared, tight, triples, variables};
use crate::{engine::Settings, sparql_syntax::query::Prebound};

/// Each of six properties has eight values, so all of them together have 262,144 solutions.
const PROPERTIES: usize = 6;
/// The most that a query here writes to disk at a time. Such solutions take far more.
const MOST: u64 = 1 << 20;

/// Something for each property.
fn each(text: impl Fn(usize) -> String) -> String {
    (0..PROPERTIES).map(text).collect()
}

#[tokio::test]
async fn patterns_after_a_filter_are_read_for_the_solutions_that_are_left() {
    let data = each(|p| format!(":a :p{p} 0 , 1 , 2 , 3 , 4 , 5 , 6 , 7 . :b :q{p} :a . "));
    let triples = triples(&data);
    let patterns = each(|p| format!("?x :p{p} ?v{p} . "));
    let filters = each(|p| format!("FILTER (?v{p} + 1 = {}) ", p + 1));
    let grouped = each(|p| format!("{{ ?x :p{p} ?v{p} }} "));
    let optional = each(|p| format!("?x :p{p} ?v{p} OPTIONAL {{ ?x :none ?w{p} }} "));
    let equal = "FILTER (?v0 = ?v1 && ?v1 = ?v2) FILTER (?v2 = ?v3) FILTER (?v3 = ?v4) \
        FILTER (?v4 = ?v5) FILTER (?v5 = 3)";
    let prebound = Prebound {
        columns: variables(&["this"]),
        ..Prebound::default()
    };
    let starts = [vec![node(":a")], vec![node(":b")]];
    for (body, expected) in [
        (format!("{patterns} {filters}"), 2),
        (format!("{filters} {patterns} VALUES ?y {{ 5 6 }}"), 4),
        (format!("VALUES ?y {{ 5 6 }} {patterns} {filters}"), 4),
        (format!("{patterns} {filters} BIND (?v1 AS ?y)"), 2),
        (format!("{grouped} {filters}"), 2),
        (format!("{optional} {filters}"), 2),
        (format!("{patterns} {equal}"), 2),
        // Only one of the starts has such statements.
        (format!("{} {filters}", patterns.replace("?x", "$this")), 1),
    ] {
        let data = Data::load(tight(), &triples).await;
        let query = format!("SELECT * {{ {body} }}");
        let found = data
            .select(&prepared(&query, &prebound).unwrap(), 1, &starts)
            .await;
        assert_eq!(found.len(), expected, "{query}");
        let peak = data.storage.0.env.disk.peak();
        println!("{} KiB: {query}", peak >> 10);
        assert!(peak < MOST, "{} KiB: {query}", peak >> 10);
    }
}

/// Filters whose value can still change have to wait.
#[tokio::test]
async fn filters_that_wait_give_what_they_give_at_the_end() {
    let triples = triples(
        ":a :p 1 ; :q 2 . :b :p 1 . :c :p 5 ; :q 6 . :d :p 'x' ; :q 7 . :a :r :b . :b :r :a .",
    );
    let prebound = Prebound {
        columns: variables(&["this"]),
        ..Prebound::default()
    };
    let starts = [vec![node(":a")], vec![node(":c")]];
    for settings in [Settings::default(), tight()] {
        let data = Data::load(settings, &triples).await;
        for (body, expected) in [
            // A value that comes later, or never.
            ("?x :p ?v OPTIONAL { ?x :q ?w } FILTER (!BOUND(?w))", 1),
            ("?x :p ?v OPTIONAL { ?x :q ?w } FILTER (BOUND(?w))", 3),
            ("FILTER (!BOUND(?w)) ?x :p ?v OPTIONAL { ?x :q ?w }", 1),
            ("?x :p ?v FILTER (!BOUND(?w))", 4),
            ("?x :p ?v FILTER (?w = 1)", 0),
            ("OPTIONAL { :b :q ?w } ?x :q ?w FILTER (?w = 2)", 1),
            (
                "OPTIONAL { :b :q ?w } FILTER (COALESCE(?w, 2) = 2) ?x :q ?w",
                1,
            ),
            ("{ ?x :p ?v } UNION { ?x :q ?w } FILTER (!BOUND(?v))", 3),
            (
                "{ ?x :p ?v } UNION { ?x :q ?w } ?x :q ?w FILTER (?w > 2)",
                4,
            ),
            // An error of a calculation leaves the variable without a value.
            ("?x :p ?v BIND (?v + 1 AS ?s) FILTER (!BOUND(?s))", 1),
            ("?x :p ?v BIND (?v + 1 AS ?s) FILTER (?s < 3)", 2),
            // The filter of a group does not see what is around it.
            ("?x :p ?v { ?x :q ?w FILTER (!BOUND(?v)) }", 3),
            ("?x :p ?v OPTIONAL { ?x :q ?w FILTER (?v < 3) }", 4),
            // It drops what `MINUS` would have dropped, and the other way round.
            ("?x :p ?v MINUS { ?x :q 2 } FILTER (?v = 1)", 1),
            (
                "?x :p ?v FILTER (?v = 1) FILTER EXISTS { ?x :r ?y FILTER (?v = 1) }",
                2,
            ),
            ("?x :p ?v FILTER ($this = :a && ?v = 1)", 2),
            (
                "?x :r ?y . ?y :r $this FILTER ($this = :a) FILTER (?x = $this)",
                1,
            ),
            // Two parts of a pattern that have nothing in common.
            ("?x :p ?v . ?y :q ?w FILTER (?v = 1) FILTER (?w = 7)", 2),
            ("?x :p ?v . ?y :q ?w FILTER (?v + 1 = ?w)", 3),
            (
                "SELECT ?x { ?x :p ?v ; :q ?w FILTER (?v = 1) FILTER (?w = 2) }",
                1,
            ),
        ] {
            // The same for each of the starts, unless the query names it.
            let expected = match body.contains("$this") || body.contains("MINUS") {
                true => expected,
                false => 2 * expected,
            };
            let (query, given) = match (body.starts_with("SELECT"), body.contains("MINUS")) {
                (true, _) => (body.to_owned(), true),
                (_, minus) => (format!("SELECT * {{ {body} }}"), !minus),
            };
            let (prebound, starts, columns) = match given {
                true => (&prebound, &starts[..], 1),
                false => (&Prebound::default(), &[vec![]][..], 0),
            };
            let query = prepared(&query, prebound).unwrap_or_else(|_| panic!("{body}"));
            let found = data.select(&query, columns, starts).await;
            assert_eq!(found.len(), expected, "{body}: {found:?}");
        }
    }
}
