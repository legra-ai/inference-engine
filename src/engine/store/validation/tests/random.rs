use super::{Found, Triple, plain::Plain, shapes, text, triples, validate};
use crate::{engine::Settings, shacl::Shapes};
use std::{collections::BTreeMap, fmt::Write as _, num::NonZeroUsize};

/// Numbers that are the same in every run.
pub(super) struct Random(pub(super) u64);
impl Random {
    pub(super) fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 8) % limit
    }
    pub(super) fn one<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len() as u64) as usize]
    }
}
const VALUES: [&str; 19] = [
    "\"a\\nb\"",
    ":C1",
    "\"b\"@en",
    "\"c\"@EN-GB",
    "\"c\"@de",
    "1",
    "2",
    "01",
    "1.0",
    "1e0",
    "\"1\"",
    "\"a\"",
    "\"ab\"@en",
    "\"x\"^^xsd:integer",
    "\"2024-01-01\"^^xsd:date",
    "true",
    "\"q\"^^:own",
    "_:b",
    ":C0",
];
const CONSTRAINTS: [&str; 20] = [
    "sh:minCount 1",
    "sh:minCount 2",
    "sh:maxCount 1",
    "sh:maxCount 0",
    "sh:hasValue 1",
    "sh:hasValue :n1",
    "sh:hasValue :absent",
    "sh:in ( 1 \"a\" :n1 :n2 )",
    "sh:class :C0",
    "sh:class ( :C1 :C2 )",
    "sh:class :C3",
    "sh:datatype xsd:integer",
    "sh:datatype :own",
    "sh:nodeKind sh:IRI",
    "sh:nodeKind sh:BlankNodeOrLiteral",
    "sh:minInclusive 1",
    "sh:maxExclusive 2",
    "sh:minLength 2",
    "sh:maxLength 1",
    "sh:pattern \"1\"",
];
/// The last ones lead from any node to most others in a large random graph.
pub(super) const PATHS: [&str; 12] = [
    "[ sh:inversePath :p0 ]",
    "( :p0 :p1 )",
    "( [ sh:inversePath :p1 ] :p2 )",
    "[ sh:alternativePath ( :p0 :p2 ) ]",
    "[ sh:zeroOrOnePath :p1 ]",
    "( rdf:type [ sh:zeroOrMorePath rdfs:subClassOf ] )",
    "( [ sh:zeroOrOnePath :p2 ] [ sh:inversePath :p0 ] )",
    "( :p0 :absent )",
    "[ sh:alternativePath ( :absent :p1 ) ]",
    "[ sh:zeroOrMorePath :p0 ]",
    "[ sh:oneOrMorePath [ sh:alternativePath ( :p1 [ sh:inversePath :p2 ] ) ] ]",
    "[ sh:inversePath ( :p0 [ sh:zeroOrMorePath :p1 ] ) ]",
];
/// Constraints about other shapes and other paths. The last eight are for property shapes only.
const OTHERS: [&str; 52] = [
    "sh:uniqueValuesFor :p0",
    "sh:uniqueValuesFor ( :p1 :p2 ) , :p1",
    "sh:node :T8",
    "sh:condition :T0",
    "sh:condition :T2, :T6",
    "sh:condition :C0, :Off",
    "sh:node :T9",
    "sh:closed sh:ByTypes",
    "sh:closed sh:ByTypes ; sh:ignoredProperties ( :p2 )",
    "sh:not :T0 {| sh:severity sh:Info |}",
    "sh:node :T0 {| sh:deactivated true |} , :T1",
    "sh:or ( :T0 :T7 ) {| sh:severity sh:Warning |}",
    "sh:minListLength 1",
    "sh:maxListLength 2",
    "sh:uniqueMembers true",
    "sh:uniqueMembers false",
    "sh:memberShape :T0",
    "sh:memberShape :T3 ; sh:minListLength 2",
    "sh:singleLine true",
    "sh:subsetOf :p1",
    "sh:subsetOf [ sh:inversePath :p2 ]",
    "sh:rootClass :C0",
    "sh:rootClass ( :C1 :C3 )",
    "sh:someValue :T2",
    "sh:node :T0",
    "sh:node :T1, :T2",
    "sh:not :T2",
    "sh:not :T3",
    "sh:and ( :T0 :T4 )",
    "sh:or ( :T0 :T2 )",
    "sh:or ( :T5 :T3 :T1 )",
    "sh:xone ( :T0 :T1 )",
    "sh:xone ( :T3 :T3 )",
    "sh:xone ( :T3 )",
    "sh:or ( :T1 :Off )",
    "sh:not :Off",
    "sh:closed true",
    "sh:closed true ; sh:ignoredProperties ( :p1 rdf:type )",
    "sh:equals :p1",
    "sh:equals ( :p1 :p0 )",
    "sh:disjoint :p1",
    "sh:disjoint [ sh:inversePath :p0 ]",
    "sh:languageIn ( \"en\" \"DE\" )",
    "sh:node :T6",
    "sh:lessThan :p1",
    "sh:lessThanOrEquals :p2",
    "sh:uniqueLang true",
    "sh:qualifiedValueShape :T0 ; sh:qualifiedMinCount 1 ; sh:qualifiedMaxCount 1",
    "sh:qualifiedValueShape :T3 ; sh:qualifiedMinCount 2 ; sh:qualifiedValueShapesDisjoint true",
    "sh:qualifiedValueShape :T4 ; sh:qualifiedMaxCount 0 ; sh:qualifiedValueShapesDisjoint true",
    "sh:reifierShape :T1",
    "sh:reifierShape :T0, :T3 ; sh:reificationRequired true",
];
/// The shapes that these name. They lead to each other, and never back.
const NESTED: &str = ":T0 sh:nodeKind sh:IRI .
    :T1 sh:property [ sh:path :p0 ; sh:minCount 1 ; sh:node :T0 ] .
    :T2 sh:class :C0 ; sh:not [ sh:property [ sh:path :p1 ; sh:maxCount 1 ] ] .
    :T3 sh:or ( :T2 [ sh:path ( :p0 :p1 ) ; sh:minCount 1 ] ) .
    :T4 sh:property [ sh:path :p2 ; sh:qualifiedValueShape :T0 ; sh:qualifiedMinCount 1 ] ;
        sh:xone ( :T0 :T5 ) .
    :T5 sh:closed true ; sh:ignoredProperties ( :p0 :p2 rdf:type rdfs:subClassOf ) .
    :T6 sh:property [ sh:path :p1 ; sh:minCount 1 ; sh:severity sh:Info ] ; sh:minLength 1 .
    :T7 sh:nodeKind sh:Literal {| sh:severity sh:Info |} ; sh:class :C1 .
    :C0 a rdfs:Class, sh:NodeShape ; sh:property [ sh:path :p0 ] .
    :C1 a rdfs:Class ; rdfs:subClassOf :C0 .
    [] sh:targetClass :C1 ; sh:property [ sh:path :p1 ] .
    :C2 a sh:NodeShape ; sh:property [ sh:path :p2 ] .
    :T8 sh:targetClass :C2 ; sh:targetWhere :T1 ; sh:uniqueValuesFor :p0 .
    :T9 sh:condition [ sh:condition :T0 ; sh:class :C1 ] ; sh:property [ sh:path :p1 ;
        sh:condition :T1 ; sh:minCount 1 ] .
    :T10 sh:path :p1 ; sh:minCount 1 .
    :Off sh:nodeKind sh:Literal ; sh:deactivated true .
";
pub(super) fn data(random: &mut Random, nodes: u64, count: u64) -> Vec<Triple> {
    let mut turtle = String::new();
    for _ in 0..count {
        let subject = random.below(nodes);
        match random.below(12) {
            10 => {
                let (property, value) = (random.below(3), random.one(&VALUES));
                let [a, b] = [0; 2].map(|_| random.below(nodes));
                let list = random.one(&["()", "( A )", "( A B )", "( A V A )", "( ( A ) V 1 )"]);
                let list = list
                    .replace('A', &format!(":n{a}"))
                    .replace('B', &format!(":n{b}"));
                writeln!(
                    turtle,
                    ":n{subject} :p{property} {} .",
                    list.replace('V', value)
                )
            }
            // Mostly no complete list, and sometimes one that comes back to itself.
            11 => {
                let [first, rest] = [0; 2].map(|_| random.below(nodes));
                let rest = random
                    .one(&["()", ":nR", ":nR"])
                    .replace('R', &rest.to_string());
                writeln!(
                    turtle,
                    ":n{subject} rdf:first :n{first} ; rdf:rest {rest} ."
                )
            }
            0 | 1 => writeln!(turtle, ":n{subject} a :C{} .", random.below(4)),
            2 if count < 1000 => {
                let (below, above) = (random.below(4), random.below(4));
                writeln!(turtle, ":C{below} rdfs:subClassOf :C{above} .")
            }
            3..=6 => {
                let (property, value) = (random.below(3), random.one(&VALUES));
                let about = match random.below(6) {
                    0 => format!("~ :n{} ~ :n{}", random.below(nodes), random.below(nodes)),
                    1 => "{| :p0 :n1 |}".to_owned(),
                    _ => String::new(),
                };
                writeln!(turtle, ":n{subject} :p{property} {value} {about} .")
            }
            _ => {
                let (property, value) = (random.below(3), random.below(nodes));
                writeln!(turtle, ":n{subject} :p{property} :n{value} .")
            }
        }
        .unwrap();
    }
    let mut triples = triples(&turtle);
    // The plain evaluation takes each one for a value of its own.
    let mut seen = std::collections::HashSet::new();
    triples.retain(|triple| seen.insert(triple.clone()));
    triples
}
fn some_shapes(random: &mut Random, paths: &[&str]) -> Shapes {
    let mut turtle = String::new();
    for shape in 0..6 {
        write!(turtle, ":S{shape} a sh:NodeShape ").unwrap();
        for _ in 0..1 + random.below(2) {
            let target = match random.below(7) {
                5 => format!("sh:targetWhere :T{}", random.below(10)),
                6 => format!(
                    "sh:targetWhere {}",
                    random.one(&["[ sh:class :C1 ]", ":T10", ":Off"])
                ),
                0 | 1 => format!("sh:targetClass :C{}", random.below(5)),
                2 => format!("sh:targetNode :n{}, 1", random.below(12)),
                3 => format!("sh:targetSubjectsOf :p{}", random.below(4)),
                _ => format!("sh:targetObjectsOf :p{}", random.below(4)),
            };
            write!(turtle, "; {target} ").unwrap();
        }
        // Constraints of the node itself; it has no counts.
        let constraint = CONSTRAINTS[4 + random.below(16) as usize];
        write!(turtle, "; {constraint} ").unwrap();
        if random.below(2) == 0 {
            write!(turtle, "; {} ", random.one(&OTHERS[..44])).unwrap();
        }
        for property in 0..random.below(3) {
            let shape = 10 * shape + property;
            write!(turtle, "; sh:property :P{shape} ").unwrap();
        }
        writeln!(turtle, ".").unwrap();
        for property in 0..3 {
            let shape = 10 * shape + property;
            let is_short = random.below(2) == 0;
            let path = format!(":p{}", random.below(4));
            let path = if is_short { &path } else { random.one(paths) };
            write!(turtle, ":P{shape} sh:path {path} ").unwrap();
            let first = random.below(20) as usize;
            for constraint in [first, (first + 7) % 20] {
                write!(turtle, "; {} ", CONSTRAINTS[constraint]).unwrap();
            }
            if random.below(3) > 0 {
                // The last two are only for a path that is a property.
                let others = &OTHERS[..OTHERS.len() - if is_short { 0 } else { 2 }];
                write!(turtle, "; {} ", random.one(others)).unwrap();
            }
            // Later shapes only, so that none refers to itself.
            if random.below(2) == 0 {
                write!(turtle, "; sh:property :P{} ", 100 + random.below(3)).unwrap();
            }
            writeln!(turtle, ".").unwrap();
        }
    }
    for shape in 100..103 {
        let constraint = random.one(&CONSTRAINTS);
        writeln!(
            turtle,
            ":P{shape} sh:path :p{} ; {constraint} .",
            random.below(3)
        )
        .unwrap();
    }
    // Two different constraints of one kind are ill-formed, except for these.
    let mut kept = String::new();
    for line in turtle.lines() {
        let mut kinds = std::collections::HashSet::new();
        let parts = line.trim_end_matches('.').split("; ").map(str::trim);
        let parts: Vec<_> = parts
            .filter(|part| {
                let kind = part.split(' ').next().unwrap();
                ["sh:targetClass", "sh:property", "sh:hasValue", "sh:class"].contains(&kind)
                    || kinds.insert(kind.to_owned())
            })
            .collect();
        writeln!(kept, "{} .", parts.join("; ")).unwrap();
    }
    kept.push_str(NESTED);
    shapes(&triples(&kept))
}

#[tokio::test]
async fn random_graphs_have_the_results_of_the_plain_evaluation() {
    let mut random = Random(0x5bd1_e995_1234_5678);
    let (mut results, mut empty) = (0, 0);
    for round in 0..150 {
        let count = 10 + random.below(80);
        let data = data(&mut random, 12, count);
        let shapes = some_shapes(&mut random, &PATHS);
        let expected = Plain {
            data: &data,
            shapes: &shapes,
        }
        .validate();
        let found = validate(Settings::default(), &[(None, &data)], &shapes).await;
        let differing = |a: &BTreeMap<Found, u64>, b: &BTreeMap<Found, u64>| {
            let only = a
                .iter()
                .filter(|(found, times)| b.get(*found) != Some(*times));
            let only = only.map(|((shape, constraint, _, focus, value), times)| {
                let constraint = constraint.split('(').next().unwrap();
                format!("{} {constraint} {focus} {value:?} {times}", text(shape))
            });
            only.collect::<Vec<_>>()
        };
        let (extra, missing) = (differing(&found, &expected), differing(&expected, &found));
        assert_eq!(
            [missing, extra],
            [const { Vec::<String>::new() }; 2],
            "round {round}"
        );
        results += found.len();
        empty += usize::from(found.is_empty());
    }
    assert!(results > 2000 && empty < 10, "{results} {empty}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn memory_and_workers_change_nothing() {
    let mut random = Random(0x1234_5678_9abc_def1);
    let data = data(&mut random, 8_000, 40_000);
    let shapes = some_shapes(&mut random, &PATHS[..9]);
    let mut before = None;
    for (memory, workers) in [(None, 1), (None, 8), (Some(1 << 20), 1), (Some(1 << 20), 4)] {
        let settings = Settings {
            memory,
            workers: NonZeroUsize::new(workers),
            ..Settings::default()
        };
        let found = validate(settings, &[(None, &data)], &shapes).await;
        assert!(found.len() > 5_000, "{}", found.len());
        let before = before.get_or_insert_with(|| found.clone());
        assert!(*before == found, "{memory:?} {workers}");
    }
}
