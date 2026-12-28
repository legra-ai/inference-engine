//! Functions that need more than their arguments, and hash functions.
use super::{Data, drafts::people, prepared, tight, triples};
use crate::engine::Settings;
use std::time::{Duration, SystemTime};

/// The texts of what a query of one variable finds for the first start.
async fn value(expression: &str) -> Option<String> {
    let query = format!("SELECT (({expression}) AS ?v) {{ $this :p ?x }}");
    let mut found = people().select(&query).await;
    let (place, mut texts) = found.remove(0);
    assert_eq!(place, 0);
    texts.remove(0)
}
#[tokio::test]
async fn hashes_are_those_of_the_specification() {
    for (function, digits) in [
        ("MD5", "900150983cd24fb0d6963f7d28e17f72"),
        ("SHA1", "a9993e364706816aba3e25717850c26c9cd0d89d"),
        (
            "SHA256",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            "SHA384",
            "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed\
             8086072ba1e7cc2358baeca134c825a7",
        ),
        (
            "SHA512",
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
             2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
        ),
    ] {
        let same = format!("{function}('abc') = '{digits}'");
        assert_eq!(value(&same).await, value("true").await, "{function}");
        // Only for `xsd:string`.
        for other in ["'abc'@en", "1", ":a"] {
            let expression = format!("{function}({other})");
            assert_eq!(value(&expression).await, None, "{expression}");
        }
    }
    let same = "MD5('') = 'd41d8cd98f00b204e9800998ecf8427e'";
    assert_eq!(value(same).await, value("true").await);
    // The bytes of UTF-8.
    let same = "MD5('é') = '66ddcd97cfdeabb2f6fb8a999b4bc76f'";
    assert_eq!(value(same).await, value("true").await);
}
#[tokio::test]
async fn now_is_the_time_of_the_run() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_millis(1_000_000_000_500);
    let asked = people();
    let query = "SELECT ?n ?m { $this a :C BIND(NOW() AS ?n) { SELECT (NOW() AS ?m) { } } }";
    let query = prepared(query, &asked.prebound()).unwrap();
    for settings in [Settings::default(), tight()] {
        let settings = Settings { now, ..settings };
        let data = Data::load(settings, &triples(asked.data)).await;
        let found = data.select(&query, 1, &asked.values()).await;
        assert_eq!(found.len(), 3);
        for text in found.into_iter().flat_map(|(_, texts)| texts) {
            let text = text.unwrap();
            assert!(text.contains("2001-09-09T01:46:40.500Z"), "{text}");
            assert!(text.contains("dateTime"), "{text}");
        }
    }
    let parts = "YEAR(NOW()) >= 2026 && TZ(NOW()) = 'Z' && DATATYPE(NOW()) = xsd:dateTime";
    assert_eq!(value(parts).await, value("true").await);
}
/// The same text gives the same node in one solution, and another one in others.
#[tokio::test]
async fn a_text_has_a_blank_node_for_each_solution() {
    let yes = [0, 1, 2].as_slice();
    for (query, places) in [
        (
            "ASK { BIND(BNODE('x') AS ?a) BIND(BNODE('x') AS ?b) FILTER(?a = ?b) }",
            yes,
        ),
        ("ASK { FILTER(BNODE('x') = BNODE('x')) }", yes),
        ("ASK { FILTER(BNODE('x') = BNODE('y')) }", &[]),
        ("ASK { FILTER(BNODE('x') = BNODE()) }", &[]),
        // Only for `xsd:string`.
        ("ASK { FILTER(isBLANK(BNODE(1))) }", &[]),
        ("ASK { FILTER(isBLANK(BNODE('x'@en))) }", &[]),
        (
            "ASK { { SELECT (BNODE('x') AS ?a) (1 AS ?n) (BNODE('x') AS ?b) { } } \
             FILTER(?a = ?b) }",
            yes,
        ),
        // Equal solutions are two, and each has its own.
        (
            "ASK { { SELECT (COUNT(DISTINCT ?a) AS ?n) { { } UNION { } \
             BIND(BNODE('x') AS ?a) BIND(BNODE('x') AS ?b) FILTER(?a = ?b) } } FILTER(?n = 2) }",
            yes,
        ),
        (
            "ASK { { SELECT (COUNT(DISTINCT ?a) AS ?n) { VALUES ?v { 1 2 3 } \
             BIND(BNODE('x') AS ?a) } } FILTER(?n = 3) }",
            yes,
        ),
        // Each has its own solutions, though the values are equal.
        (
            "ASK { { SELECT (BNODE('x') AS ?a) { VALUES ?v { 1 } } } \
             { SELECT (BNODE('x') AS ?b) { VALUES ?w { 1 } } } FILTER(?a = ?b) }",
            &[],
        ),
        // Those of the EXISTS are others, and the ones around it stay the same.
        (
            "ASK { BIND(BNODE('x') AS ?a) BIND(EXISTS { FILTER(?a = BNODE('x')) } AS ?c) \
             BIND(EXISTS { FILTER(isBLANK(BNODE('x'))) } AS ?d) \
             BIND(BNODE('x') AS ?b) FILTER(?a = ?b && !?c && ?d) }",
            yes,
        ),
        // Before the groups are made.
        (
            "ASK { { SELECT ?a (SAMPLE(?c) AS ?b) { VALUES ?v { 1 2 } BIND(BNODE('x') AS ?c) } \
             GROUP BY (BNODE('x') AS ?a) HAVING(?a = SAMPLE(?c)) } FILTER(?a = ?b) }",
            yes,
        ),
        // The VALUES at the end make other solutions.
        (
            "ASK { { SELECT ?a (BNODE('x') AS ?b) { BIND(BNODE('x') AS ?a) } VALUES ?v { 1 } } \
             FILTER(?a = ?b) }",
            &[],
        ),
        // A pattern in between makes other solutions.
        (
            "ASK { BIND(BNODE('x') AS ?a) VALUES ?v { 1 } BIND(BNODE('x') AS ?b) \
             FILTER(?a = ?b) }",
            &[],
        ),
    ] {
        assert_eq!(people().ask(query).await, places, "{query}");
    }
}
/// Solutions on disk keep what their nodes belong to.
#[tokio::test]
async fn a_text_has_the_same_blank_node_with_little_memory() {
    let query = "SELECT ?a ?b { { } UNION { } BIND(BNODE('x') AS ?a) BIND(BNODE('x') AS ?b) }";
    let found = people().select(query).await;
    assert_eq!(found.len(), 6);
    let mut nodes: Vec<_> = found.into_iter().map(|(_, texts)| texts).collect();
    assert!(nodes.iter().all(|pair| pair[0] == pair[1]));
    nodes.sort_unstable();
    nodes.dedup();
    assert_eq!(nodes.len(), 6);
}
