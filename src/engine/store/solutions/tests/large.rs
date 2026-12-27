//! Keys with more rows than fit in one block.
use super::{Data, Solutions, node, prepared, tight, triples, variables};
use crate::{engine::Settings, sparql_syntax::query::Prebound};
use std::fmt::Write as _;

const MANY: u64 = 30_000;

#[tokio::test]
async fn the_rows_of_a_key_can_go_on_in_later_blocks() {
    // `:v` has two statements, and `MANY` nodes have it as their value.
    let mut turtle = ":v :q 1 , 2 . :v :r :v .".to_owned();
    for number in 0..MANY {
        // More statements with `:q`, so that a pattern starts with the others.
        write!(turtle, ":n{number} :p :v . :m{number} :q 7 , 8 .").unwrap();
    }
    let triples = triples(&turtle);
    let prebound = Prebound {
        columns: variables(&["this"]),
        ..Prebound::default()
    };
    let starts = [vec![node(":v")], vec![node(":n1")], vec![node(":v")]];
    for settings in [Settings::default(), tight()] {
        let data = Data::load(settings, &triples).await;
        for (query, expected) in [
            ("SELECT * { ?s :p ?v . ?v :q ?w }", 6 * MANY),
            ("SELECT * { { ?s :p ?v } { ?v :q ?w } }", 6 * MANY),
            ("SELECT * { { ?v :q ?w } { ?s :p ?v } }", 6 * MANY),
            ("SELECT * { ?s :p ?v OPTIONAL { ?v :q ?w } }", 6 * MANY),
            ("SELECT * { ?v :q ?w OPTIONAL { ?s :p ?v } }", 12 * MANY),
            (
                "SELECT * { ?s :p ?v OPTIONAL { ?v :q ?w FILTER(?w < 2) } }",
                3 * MANY,
            ),
            ("SELECT * { ?s :p ?v FILTER EXISTS { ?v :q ?w } }", 3 * MANY),
            (
                "SELECT * { ?s :p ?v FILTER NOT EXISTS { ?v :q 3 } }",
                3 * MANY,
            ),
            ("SELECT * { ?s :p $this }", 2 * MANY),
            ("SELECT * { ?s :p/:q ?w . $this :r ?s2 }", 4 * MANY),
            ("SELECT * { ?s :p/:r* $this }", 2 * MANY),
            ("SELECT ?v { ?s :p ?v } LIMIT 20000", 60_000),
            ("SELECT ?v { ?s :p ?v } OFFSET 20000 LIMIT 5", 15),
            ("SELECT DISTINCT ?v { ?s :p ?v } ORDER BY ?s", 3),
            ("SELECT (COUNT(?s) AS ?n) { ?s :p ?v } GROUP BY ?v", 3),
        ] {
            let plan = prepared(query, &prebound).unwrap();
            let starts = data.starts(1, &starts).await;
            let found = Solutions::of(&plan, &data.statements, starts).await;
            assert_eq!(found.unwrap().count(), expected, "{query}");
        }
        let query = "SELECT * { ?s :p ?v MINUS { ?v :q ?w } }";
        let plan = prepared(query, &Prebound::default()).unwrap();
        let starts = data.starts(0, &[vec![]]).await;
        let found = Solutions::of(&plan, &data.statements, starts).await;
        assert_eq!(found.unwrap().count(), 0);
    }
}
