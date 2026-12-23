//! The rules of OWL 2 RL that read a list, against the rules as they are written down.
mod list_support;
mod naive;
mod owl_support;
mod support;
use inference_engine::reasoning::{
    Limit, MalformedList, Reasoner, ReasoningError, RuleBlock, RuleSelection,
};
use list_support::{list, program, with_intersections, with_lists};
use naive::{Naive, Triple};
use owl_support::Graph;
use std::collections::BTreeSet;
use support::{Store, limits};

fn selection(blocks: &[RuleBlock]) -> RuleSelection {
    let blocks = blocks.iter().copied();
    blocks.chain([RuleBlock::OwlLists]).collect()
}
fn store(graph: &Graph) -> Store {
    let mut store = Store::new([]);
    for triple in &graph.0 {
        let triple = triple.each_ref().map(|iri| store.iri(iri));
        store.asserted.insert(triple);
    }
    store
}
async fn close(blocks: &[RuleBlock], store: &mut Store) {
    let reasoner = Reasoner::for_rules(&selection(blocks), limits(4000, 200, 1_000_000_000));
    reasoner.run(store).await.unwrap();
}
fn all(store: &Store) -> BTreeSet<Triple> {
    store.asserted.union(&store.inferred).copied().collect()
}

#[tokio::test]
async fn random_graphs_have_the_facts_and_proofs_of_the_plain_rules() {
    let relational = [RuleBlock::RdfsCore, RuleBlock::OwlRelational];
    let equality = [RuleBlock::OwlRelational, RuleBlock::OwlEquality];
    let (mut compared, mut derived) = (0, 0);
    for seed in 0..40 {
        for (blocks, equal, make) in [
            (&relational[..], false, with_lists as fn(_, _, _) -> _),
            (&equality[..], true, with_lists),
            (&relational[..], false, with_intersections),
            (&equality[..], true, with_intersections),
        ]
        .into_iter()
        // The larger graphs take most of the time.
        .take(if seed % 3 == 0 { 4 } else { 2 })
        {
            let graph = make(seed, 24, equal);
            let program = program(&selection(blocks));
            for hide_additions in [false, true] {
                let mut store = store(&graph);
                store.hide_additions = hide_additions;
                let one = store.iri("urn:one");
                store.ones = [one].into();
                let naive = Naive::new(&program, |iri| store.iri(iri));
                let naive = naive.with_ones([one].into());
                let Some(expected) = naive.close_within(&store.asserted, 350) else {
                    continue;
                };
                close(blocks, &mut store).await;
                assert_eq!(all(&store), expected, "seed {seed}, equal {equal}");
                assert!(store.malformed.is_empty(), "seed {seed}");
                naive.check_proofs(&store.asserted, &store.evidence);
                derived += naive.list_proofs(&store.evidence);
                compared += 1;
            }
        }
    }
    assert!(compared > 50 && derived > 100, "{compared} {derived}");
}

#[tokio::test]
async fn a_long_list_gives_its_facts() {
    const MEMBERS: usize = 300;
    let mut graph = Graph::default();
    let members: Vec<_> = (0..MEMBERS).map(|i| format!("urn:m{}", i % 100)).collect();
    let head = list(&mut graph, "urn:l", &members);
    graph.add("urn:all", "owl:intersectionOf", &head);
    graph.add("urn:one", "owl:oneOf", &head);
    let mut text = Store {
        more_iris: 1024,
        ..Store::default()
    };
    for triple in &graph.0 {
        let triple = triple.each_ref().map(|iri| text.iri(iri));
        text.asserted.insert(triple);
    }
    for member in members.iter().take(100) {
        let row = ["urn:x", "rdf:type", member].map(Graph::expand);
        let row = row.each_ref().map(|iri| text.iri(iri));
        text.asserted.insert(row);
    }
    close(&[], &mut text).await;
    let class = ["urn:x", "rdf:type", "urn:all"].map(Graph::expand);
    let class = class.each_ref().map(|iri| text.iri(iri));
    assert!(text.inferred.contains(&class));
    // One subclass and one member for each name, and the member of the intersection.
    assert_eq!(text.inferred.len(), 100 + 100 + 1);
}

#[tokio::test]
async fn what_is_no_list_is_reported_and_not_used() {
    let broken = |rows: &[[&str; 3]]| {
        let mut graph = Graph::default();
        graph.add("urn:c", "owl:oneOf", "urn:l");
        graph.add("urn:l", "rdf:first", "urn:a");
        for [s, p, o] in rows {
            graph.add(s, p, o);
        }
        graph
    };
    let cases = [
        (broken(&[]), MalformedList::Incomplete),
        (
            broken(&[["urn:l", "rdf:rest", "urn:k"]]),
            MalformedList::Incomplete,
        ),
        (
            broken(&[["urn:l", "rdf:rest", "urn:l"]]),
            MalformedList::Cyclic,
        ),
        (
            broken(&[
                ["urn:l", "rdf:rest", "urn:k"],
                ["urn:k", "rdf:first", "urn:b"],
                ["urn:k", "rdf:rest", "urn:l"],
            ]),
            MalformedList::Cyclic,
        ),
        (
            broken(&[
                ["urn:l", "rdf:rest", "rdf:nil"],
                ["urn:l", "rdf:first", "urn:b"],
            ]),
            MalformedList::Ambiguous,
        ),
        (
            broken(&[
                ["urn:l", "rdf:rest", "rdf:nil"],
                ["urn:l", "rdf:rest", "urn:k"],
            ]),
            MalformedList::Ambiguous,
        ),
    ];
    for (graph, reason) in cases {
        let mut store = store(&graph);
        close(&[], &mut store).await;
        assert!(store.inferred.is_empty(), "{reason:?}");
        let row = ["urn:c", "owl:oneOf", "urn:l"].map(Graph::expand);
        let row = row.each_ref().map(|iri| store.iri(iri));
        assert_eq!(store.malformed, [(row, reason)]);
    }
}

#[tokio::test]
async fn a_list_becomes_one_when_its_values_turn_out_equal() {
    let mut graph = Graph::default();
    list(&mut graph, "urn:l", &["urn:a".to_owned()]);
    graph.add("urn:l", "rdf:first", "urn:b");
    graph.add("urn:c", "owl:oneOf", "urn:l");
    // Both are the one value of a functional property, which only a rule finds out.
    graph.add("urn:p", "rdfs:subPropertyOf", "urn:f");
    graph.add("urn:f", "rdf:type", "owl:FunctionalProperty");
    graph.add("urn:s", "urn:p", "urn:a");
    graph.add("urn:s", "urn:p", "urn:b");
    let mut store = store(&graph);
    close(&[RuleBlock::OwlEquality], &mut store).await;
    assert!(store.malformed.is_empty());
    for member in ["urn:a", "urn:b"] {
        let fact = [member, "rdf:type", "urn:c"].map(Graph::expand);
        let fact = fact.each_ref().map(|iri| store.iri(iri));
        assert!(store.inferred.contains(&fact));
    }
}

#[tokio::test]
async fn reading_lists_respects_the_limit_of_rows() {
    let mut graph = Graph::default();
    let members: Vec<_> = (0..20).map(|i| format!("urn:m{i}")).collect();
    let head = list(&mut graph, "urn:l", &members);
    graph.add("urn:c", "owl:oneOf", &head);
    let reasoner = Reasoner::for_rules(&selection(&[]), limits(4000, 200, 30));
    let result = reasoner.run(&mut store(&graph)).await;
    assert!(matches!(
        result,
        Err(ReasoningError::LimitExceeded(Limit::Matches))
    ));
}
