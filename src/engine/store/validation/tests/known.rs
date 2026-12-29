//! Passes that use what others have found out, against passes that decide everything themselves.
use super::{
    Basis, Hierarchy, Triple, Validator, found_in, load, random::Random, shapes_of, triples,
    validate_with,
};
use crate::{engine::Settings, shacl::Shapes};
use std::{fmt::Write as _, num::NonZeroUsize, sync::Arc};

const SHAPES: u64 = 4;
const NODES: u64 = 6;

/// A shape for the values of a property, which the data or the constraint names.
fn next(random: &mut Random) -> String {
    let by = match random.below(2) {
        0 => "[ <http://www.w3.org/ns/shacl-node-expr#pathValues> :shape ]".to_owned(),
        _ => format!(":T{}", random.below(SHAPES)),
    };
    let property = random.below(2);
    format!("sh:property [ sh:path :p{property} ; sh:nodeByExpression {by} ]")
}
fn some_shapes(random: &mut Random) -> String {
    let mut turtle = String::new();
    for shape in 0..SHAPES {
        write!(
            turtle,
            ":T{shape} a sh:NodeShape ; sh:targetSubjectsOf :p0 ; sh:targetObjectsOf :p1 "
        )
        .unwrap();
        if random.below(2) == 0 {
            write!(turtle, "; sh:property [ sh:path :wrong ; sh:maxCount 0 ] ").unwrap();
        }
        for _ in 0..1 + random.below(3) {
            let (one, two) = (next(random), next(random));
            let constraint = match random.below(5) {
                0 => format!("sh:not [ {one} ]"),
                1 => format!("sh:or ( [ {one} ] [ {two} ] )"),
                2 => format!("sh:condition [ {one} ]"),
                3 => format!("sh:node [ {one} ; sh:condition [ {two} ] ]"),
                _ => one,
            };
            write!(turtle, "; {constraint} ").unwrap();
        }
        turtle.push_str(".\n");
    }
    turtle
}
/// All statements lead to a node with a higher number, unless there is a circle.
fn some_data(random: &mut Random, has_circle: bool) -> Vec<Triple> {
    let mut turtle = String::new();
    for _ in 0..8 {
        let from = random.below(NODES - 1);
        let to = from + 1 + random.below(NODES - 1 - from);
        writeln!(turtle, ":n{from} :p{} :n{to} .", random.below(2)).unwrap();
    }
    for node in 0..NODES {
        if random.below(3) > 0 {
            writeln!(turtle, ":n{node} :shape :T{} .", random.below(SHAPES)).unwrap();
        }
        if random.below(3) == 0 {
            writeln!(turtle, ":n{node} :wrong 1 .").unwrap();
        }
    }
    if has_circle {
        let last = NODES - 1;
        writeln!(turtle, ":n{last} :p0 :n{} .", random.below(last)).unwrap();
    }
    triples(&turtle)
}
/// The results as text. `None` if the shapes could not be used.
async fn found(
    settings: Settings,
    data: &[Triple],
    shapes: &Shapes,
    keeps_decisions: bool,
) -> Option<Vec<String>> {
    let storage = load(settings, &[(None, data)]).await;
    let all = Arc::new(shapes.clone());
    let hierarchy = Hierarchy::default();
    let validator = Validator::new(storage.clone(), all, hierarchy, Basis::Stated);
    let mut validator = validator.await.unwrap();
    let plan = Arc::get_mut(&mut validator.plan).unwrap();
    assert!(plan.keeps_decisions);
    plan.keeps_decisions = keeps_decisions;
    let results = validate_with(&storage, validator).await.ok()?;
    let found = found_in(&results).await.into_iter();
    Some(found.map(|one| format!("{one:?}")).collect())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_is_known_changes_nothing() {
    let mut random = Random(0x3c6e_f372_fe94_f82b);
    let (mut results, mut circles) = (0, 0);
    for round in 0..80 {
        let turtle = some_shapes(&mut random);
        let shapes = shapes_of(&turtle);
        let data = some_data(&mut random, round % 8 == 7);
        let expected = found(Settings::default(), &data, &shapes, false).await;
        for (memory, workers) in [(None, 1), (None, 8), (Some(1 << 20), 4)] {
            let settings = Settings {
                memory,
                workers: NonZeroUsize::new(workers),
                ..Settings::default()
            };
            let found = found(settings, &data, &shapes, true).await;
            assert_eq!(
                found, expected,
                "round {round}, {workers} workers\n{turtle}\n{data:?}"
            );
        }
        circles += usize::from(expected.is_none());
        results += expected.map_or(0, |found| found.len());
    }
    assert!(results > 200 && circles > 2, "{results} {circles}");
}
