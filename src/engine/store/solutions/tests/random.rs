use super::{
    Data,
    generator::{Generator, Random, TERMS, Writer},
    node, prepared,
    reference::Reference,
    tight, triples, variables,
};
use crate::{engine::Settings, shacl::tests::PREFIXES, sparql_syntax::query::Prebound};
use std::fmt::Write as _;

fn data(random: &mut Random) -> String {
    let mut turtle = String::new();
    for _ in 0..3 + random.below(12) {
        let subject = random.one(&[":a", ":b", ":c", ":d", "_:n", ":p"]);
        let property = random.one(&[":p", ":q", ":r", ":s", ":p"]);
        let object = random.one(&[
            ":a",
            ":b",
            ":c",
            ":d",
            "_:n",
            "1",
            "2",
            "\"x\"",
            "true",
            "<<( :a :p :b )>>",
            "<<( :b :q 1 )>>",
        ]);
        writeln!(turtle, "{subject} {property} {object} .").unwrap();
    }
    turtle
}
/// Whether values come from outside, and whether there are paths.
async fn compare(seeds: std::ops::Range<u64>, has_values: bool, has_paths: bool) {
    let mut nonempty = 0;
    for seed in seeds {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let turtle = data(&mut random);
        let settings = if seed % 4 == 0 {
            tight()
        } else {
            Settings::default()
        };
        let loaded = Data::load(settings, &triples(&turtle)).await;
        let reference = Reference::new(&format!("{PREFIXES}{turtle}"));
        let is_node = |term: &&str| {
            let mut lines = turtle.lines();
            lines.any(|line| {
                line.starts_with(&format!("{term} ")) || line.ends_with(&format!(" {term} ."))
            })
        };
        let nodes: Vec<_> = TERMS.into_iter().filter(is_node).collect();
        for _ in 0..8 {
            let count = if has_values { 1 + random.below(2) } else { 0 };
            let names = &["?this", "?that"][..count];
            let starts = 1 + random.below(5);
            let starts: Vec<Vec<&str>> = (0..starts)
                .map(|_| (0..count).map(|_| random.one(&TERMS[..9])).collect())
                .collect();
            let mut generator = Generator {
                random: &mut random,
                variables: ["?a", "?b", "?c"]
                    .iter()
                    .chain(names)
                    .map(|name| (*name).to_owned())
                    .collect(),
                bound: 0,
                has_values,
                has_paths,
                is_asked: false,
                nodes: &nodes,
            };
            let pattern = generator.group(2);
            let head = random.one(&[
                "SELECT ?a ?b ?c ?this ?that ?n0 ?n1",
                "SELECT ?a ?b ?c ?this ?that ?n0 ?n1",
                "SELECT DISTINCT ?a ?b ?n0",
            ]);
            let mut query = format!("{head} ");
            let writer = Writer {
                values: None,
                has_alternatives: true,
            };
            writer.group(&pattern, &mut query);
            let prebound = Prebound {
                columns: variables(&names.iter().map(|name| &name[1..]).collect::<Vec<_>>()),
                ..Prebound::default()
            };
            let plan = prepared(&query, &prebound).unwrap_or_else(|e| panic!("{e}: {query}"));
            let terms: Vec<Vec<_>> = starts
                .iter()
                .map(|start| start.iter().map(|value| node(value)).collect())
                .collect();
            let mut found = loaded.select(&plan, count, &terms).await;
            let mut expected = reference.select(head, &pattern, names, &starts);
            assert!(found.is_sorted_by_key(|(place, _)| *place));
            found.sort();
            expected.sort();
            nonempty += usize::from(!expected.is_empty());
            assert!(
                found == expected,
                "seed {seed}\n{turtle}\n{query}\n{starts:?}\nfound {found:?}\nexpected \
                 {expected:?}"
            );
            let answered = loaded.ask(&plan, count, &terms).await;
            expected.dedup_by_key(|(place, _)| *place);
            let expected: Vec<_> = expected.iter().map(|(place, _)| *place).collect();
            assert_eq!(
                answered, expected,
                "seed {seed}\n{turtle}\n{query}\n{starts:?}"
            );
        }
    }
    assert!(
        nonempty > 100,
        "most queries have to find something: {nonempty}"
    );
}
#[tokio::test]
async fn patterns_have_the_solutions_of_another_engine() {
    compare(1..80, false, false).await;
}
#[tokio::test]
async fn patterns_with_values_have_the_solutions_of_one_evaluation_for_each_start() {
    compare(100..200, true, false).await;
}
#[tokio::test]
async fn paths_have_the_solutions_of_one_evaluation_for_each_start() {
    compare(200..300, true, true).await;
}
