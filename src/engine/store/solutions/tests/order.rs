//! `ORDER BY`, and which solutions `LIMIT` leaves.
use super::{Data, drafts::Asked, prepared, triples, variables};
use crate::{engine::Settings, sparql_syntax::query::Prebound};
use std::{fmt::Write as _, num::NonZeroUsize};

/// Terms in the order that they have here.
const ORDER: [&str; 24] = [
    "_:a",
    "_:b",
    ":a",
    ":ab",
    ":b",
    "-INF",
    "-10",
    "-9.5",
    "0",
    "0.5",
    "1",
    "1.0",
    "2",
    "1.5e1",
    "\"10\"",
    "\"9\"",
    "false",
    "true",
    "\"2020-01-01T23:00:00+01:00\"^^xsd:dateTime",
    "\"2020-01-01T22:30:00Z\"^^xsd:dateTime",
    "\"P1M\"^^xsd:duration",
    "\"a\"@en",
    "<<( :a :p :b )>>",
    "<<( :a :p 1 )>>",
];
fn data() -> String {
    let mut data = String::new();
    for (place, term) in ORDER.iter().enumerate() {
        let term = match *term {
            "-INF" => "\"-INF\"^^xsd:double",
            term => term,
        };
        // Neither the order of the statements nor that of the subjects helps.
        writeln!(data, ":s{} :p {term} .", (place * 7) % ORDER.len()).unwrap();
        writeln!(data, ":s{} :place {place} .", (place * 7) % ORDER.len()).unwrap();
    }
    data
}
async fn places(tail: &str) -> Vec<(usize, usize)> {
    let data = data();
    let asked = Asked {
        data: &data,
        starts: &[":x", ":y"],
        constants: &[],
    };
    let query = format!("SELECT ?n {{ ?s :p ?v ; :place ?n }} {tail}");
    let found = asked.select(&query).await;
    let number = |row: &Vec<Option<String>>| {
        let text = row[0].as_deref().unwrap();
        text.split('"').nth(1).unwrap().parse().unwrap()
    };
    found
        .iter()
        .map(|(start, row)| (*start, number(row)))
        .collect()
}
#[tokio::test]
async fn all_terms_have_an_order() {
    let all = 0..ORDER.len();
    let twice = |places: Vec<usize>| -> Vec<(usize, usize)> {
        (0..2)
            .flat_map(|start| places.iter().map(move |place| (start, *place)))
            .collect()
    };
    assert_eq!(places("ORDER BY ?v").await, twice(all.clone().collect()));
    assert_eq!(
        places("ORDER BY DESC(?v)").await,
        twice(all.clone().rev().collect())
    );
    assert_eq!(
        places("ORDER BY ?v LIMIT 3 OFFSET 4").await,
        twice(vec![4, 5, 6])
    );
    assert_eq!(
        places("ORDER BY DESC(?v) LIMIT 2").await,
        twice(vec![23, 22])
    );
    // No value comes first, then the next key decides.
    let mut found = places("ORDER BY isLITERAL(?v) (1/0) isTRIPLE(?v) DESC(isIRI(?v)) ?v").await;
    found.truncate(ORDER.len());
    let expected = [2, 3, 4, 0, 1, 22, 23].into_iter().chain(5..22);
    assert_eq!(found, expected.map(|place| (0, place)).collect::<Vec<_>>());
}
#[tokio::test]
async fn order_and_distinct() {
    let asked = Asked {
        data: ":a :p 3 , 1 ; :q 2 . :b :p 2 , 3 . :c :p 1 .",
        starts: &[":x"],
        constants: &[],
    };
    for (query, expected) in [
        // The first one of equal solutions counts.
        ("SELECT DISTINCT ?s { ?s :p ?v } ORDER BY DESC(?v)", "a b c"),
        (
            "SELECT DISTINCT ?s { ?s :p ?v } ORDER BY ?v DESC(?s)",
            "c a b",
        ),
        (
            "SELECT DISTINCT ?s { ?s :p ?v } ORDER BY ?v LIMIT 1 OFFSET 2",
            "b",
        ),
        ("SELECT ?s { ?s :p ?v } ORDER BY ?v ?s", "a c b a b"),
        (
            "SELECT ?s (SUM(?v) AS ?n) { ?s :p ?v } GROUP BY ?s ORDER BY DESC(?n)",
            "b a c",
        ),
        (
            "SELECT ?s { ?s :p ?v } GROUP BY ?s ORDER BY COUNT(*) DESC(?s)",
            "c b a",
        ),
        (
            "SELECT ?s { { SELECT ?s { ?s :p ?v } ORDER BY DESC(?v) ?s LIMIT 2 } } ORDER BY DESC(?s)",
            "b a",
        ),
        (
            "SELECT ?s { ?s :p ?v } ORDER BY DESC(EXISTS { ?s :q ?w }) ?v ?s",
            "a a c b b",
        ),
    ] {
        let found = asked.select(query).await;
        let name = |row: &Vec<Option<String>>| {
            let name = row[0].clone().unwrap();
            name.trim_start_matches("<http://example.org/")
                .trim_end_matches('>')
                .to_owned()
        };
        let found: Vec<_> = found.iter().map(|(_, row)| name(row)).collect();
        assert_eq!(found.join(" "), expected, "{query}");
    }
}
/// Several names can have the same start, which is longer than what one pass compares.
#[tokio::test]
async fn long_names_have_the_order_of_all_their_text() {
    let long = |letter: &str, end: &str| format!(":{}{end}", letter.repeat(90));
    let names = [
        long("a", "1"),
        long("a", "2"),
        long("b", "1"),
        long("b", "2"),
        long("b", "3"),
        ":c".to_owned(),
        long("d", ""),
        long("d", "1"),
    ];
    // `:s0` has the last one.
    let mut data = String::new();
    for (place, name) in names.iter().rev().enumerate() {
        writeln!(data, ":s{place} :p {name} .").unwrap();
    }
    let asked = Asked {
        data: &data,
        starts: &[":x"],
        constants: &[],
    };
    let found = asked.select("SELECT ?v { ?s :p ?v } ORDER BY ?v").await;
    let found = found.iter().map(|(_, row)| row[0].as_deref().unwrap());
    let found: Vec<_> = found
        .map(|name| name.replace("http://example.org/", ":"))
        .collect();
    let expected = names.map(|name| format!("<{name}>"));
    assert_eq!(found, expected);
}
/// What `LIMIT` leaves does not depend on how the engine ran, which decides the identifiers.
#[tokio::test]
async fn a_limit_leaves_the_same_solutions_in_each_run() {
    let mut data = String::new();
    // Long names that differ only at the end need more than one pass.
    let name = |place: usize| format!(":n{}{:04}", "x".repeat(90), (place * 7919) % 5000);
    for place in 0..5000 {
        writeln!(data, "{} :p {} .", name(place), name(place + 1)).unwrap();
        writeln!(data, ":s{} :q {} .", place % 3, name(place)).unwrap();
    }
    // This one has no more than the limits, and the others have.
    writeln!(data, ":s3 :q {} , {} .", name(1), name(2)).unwrap();
    let data = triples(&data);
    let mut before = None;
    for (memory, workers) in [(None, 1), (None, 7), (Some(1 << 20), 1), (Some(1 << 20), 5)] {
        let settings = Settings {
            memory,
            workers: NonZeroUsize::new(workers),
            ..Settings::default()
        };
        // Another order of the statements gives the terms other identifiers.
        let mut data = data.clone();
        data.rotate_left(workers * 1000);
        let loaded = Data::load(settings, &data).await;
        let mut found = Vec::new();
        for query in [
            "SELECT ?v { $this :q ?v } LIMIT 4 OFFSET 1000",
            "SELECT ?v { $this :q ?v } LIMIT 2",
            "SELECT DISTINCT ?w { $this :q ?v . ?v :p ?w } LIMIT 3",
            "SELECT ?v ?w { $this :q ?v { SELECT ?v ?w { ?v :p ?w } LIMIT 3000 } } ORDER BY DESC(?w)",
            "SELECT (SAMPLE(?v) AS ?a) (SUBSTR(GROUP_CONCAT(STR(?v)), 1, 900) AS ?b) { $this :q ?v }",
        ] {
            let prebound = Prebound {
                columns: variables(&["this"]),
                ..Prebound::default()
            };
            let plan = prepared(query, &prebound).unwrap();
            let starts: Vec<_> = (0..4)
                .map(|n| vec![super::node(&format!(":s{n}"))])
                .collect();
            let mut solutions = loaded.select(&plan, 1, &starts).await;
            if !query.contains("ORDER BY") {
                solutions.sort();
            }
            let few = solutions.iter().filter(|(start, _)| *start == 3).count();
            let expected = [("OFFSET 1000", 0), ("SAMPLE", 1)];
            let expected = expected.iter().find(|(part, _)| query.contains(part));
            assert_eq!(few, expected.map_or(2, |(_, count)| *count), "{query}");
            assert!(solutions.len() >= 3, "{query}");
            found.push(solutions);
        }
        let known = before.get_or_insert_with(|| found.clone());
        for (known, found) in known.iter().zip(&found) {
            let differs = known
                .iter()
                .zip(found)
                .find(|(known, found)| known != found);
            assert_eq!(differs, None, "{memory:?} {workers}");
        }
    }
}
