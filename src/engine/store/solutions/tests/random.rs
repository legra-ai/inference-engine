use super::{
    Data,
    generated_select::Groups,
    generator::{Element, Generator, Random, TERMS, Writer},
    node, prepared,
    reference::Reference,
    tight, triples, variables,
};
use crate::{engine::Settings, shacl::tests::PREFIXES, sparql_syntax::query::Prebound};
use std::{collections::BTreeSet, fmt::Write as _};

pub(super) fn data(random: &mut Random) -> String {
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
/// What a query says about its solutions.
enum Decides {
    Solutions,
    Sequence,
    Number,
}
/// What stands before and after the pattern.
struct Shape {
    head: String,
    tail: String,
    decides: Decides,
}
impl Shape {
    fn new(random: &mut Random, pattern: &[Element]) -> Self {
        let (mut head, mut tail) = (
            "SELECT ?a ?b ?c ?this ?that ?n0 ?n1".to_owned(),
            String::new(),
        );
        let mut decides = Decides::Solutions;
        let distinct = random.one(&["", "DISTINCT "]);
        match random.below(8) {
            0 => head = "SELECT DISTINCT ?a ?b ?n0".to_owned(),
            1 | 2 => {
                let mut all = BTreeSet::from(["?a".to_owned()]);
                pattern.iter().for_each(|element| element.visible(&mut all));
                let all: Vec<_> = all.into_iter().collect();
                let keys = all.iter().filter(|_| random.is_one_of(3)).take(2);
                let keys = keys.cloned().collect();
                let groups = Groups::new(random, keys, &all);
                head = format!("SELECT {distinct}{}", groups.keys.join(" "));
                for (place, value) in groups.values.iter().enumerate() {
                    write!(head, " ({value} AS ?v{place})").unwrap();
                }
                tail = groups.tail;
            }
            3 | 4 => {
                head = format!("SELECT {distinct}?a ?b");
                tail = random.order(&["?a".to_owned(), "?b".to_owned()]);
                decides = Decides::Sequence;
            }
            5 => {
                head = format!("SELECT {distinct}?a ?c");
                tail = format!("LIMIT {} OFFSET {}", random.below(4), random.below(3));
                decides = Decides::Number;
            }
            _ => {}
        }
        Self {
            head,
            tail,
            decides,
        }
    }
}
/// Whether values come from outside, whether there are paths, and whether there are many filters.
async fn compare(seeds: std::ops::Range<u64>, [has_values, has_paths, has_filters]: [bool; 3]) {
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
            let mut pattern = generator.group(2);
            if has_filters {
                pattern = generator.filtered(pattern);
            }
            let shape = Shape::new(&mut random, &pattern);
            let head = &shape.head;
            let writer = Writer {
                values: None,
                constants: Vec::new(),
                has_alternatives: true,
            };
            let mut query = writer.text(head);
            writer.group(&pattern, &mut query);
            query.push_str(&writer.text(&shape.tail));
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
            let mut expected = reference.select((head, &shape.tail), &pattern, names, &starts);
            assert!(found.is_sorted_by_key(|(place, _)| *place));
            match shape.decides {
                Decides::Sequence => {}
                Decides::Solutions => {
                    found.sort();
                    expected.sort();
                }
                // Which ones are left is open.
                Decides::Number => {
                    for solution in found.iter_mut().chain(&mut expected) {
                        solution.1.clear();
                    }
                }
            }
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
    compare(1..80, [false, false, false]).await;
}
#[tokio::test]
async fn patterns_with_values_have_the_solutions_of_one_evaluation_for_each_start() {
    compare(100..200, [true, false, false]).await;
}
#[tokio::test]
async fn paths_have_the_solutions_of_one_evaluation_for_each_start() {
    compare(200..300, [true, true, false]).await;
}
#[tokio::test]
async fn filters_give_the_same_wherever_they_are_tested() {
    compare(300..600, [false, false, true]).await;
    compare(600..900, [true, true, true]).await;
}
