//! Queries over a graph in which terms are equal, and what they leave behind in a store.
use super::{Data, Solutions, load, node, prepared, triples, variables};
use crate::{
    engine::{
        Settings,
        choice::{SameAs, ShownTo},
        id::Id,
        source::Store,
        store::Handle,
        work::Work,
    },
    reasoning::{
        EqualityRound, EqualityVocabulary, LiteralTyping, ReasoningStore, RoundStep, RuleSelection,
    },
    sparql_syntax::query::Prebound,
};
use rdf_reasoning::{RdfMappedDatatype, RdfSelectedDatatype, XsdDatatype};
use std::sync::Arc;

const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const SAME: &str = "<http://www.w3.org/2002/07/owl#sameAs>";

/// The graph of a store, for whoever reasons over it.
async fn open(turtle: &str) -> (Handle, Store) {
    // Such an output compares the values of literals, whatever the rules are.
    let settings = Settings {
        same_as: Some(SameAs::Expanded),
        ..Settings::default()
    };
    let storage = load(settings, &[(None, &triples(turtle))]).await;
    let rules = RuleSelection::default();
    storage
        .settle_equality(&rules, ShownTo::Nobody)
        .await
        .unwrap();
    let graph = storage.next_graph(None).await.unwrap().unwrap();
    let work = Arc::new(Work::new(100_000));
    let store = Store::new(storage.clone(), graph, work);
    (storage, store)
}
/// Give everything that is equal one name.
async fn equate(store: &mut Store) {
    let round = EqualityRound {
        vocabulary: EqualityVocabulary::resolve(store, true).await.unwrap(),
        earlier: None,
        review: None,
    };
    assert!(store.begin_equality(round).await.unwrap());
    while !matches!(store.next_step().await.unwrap(), RoundStep::Done { .. }) {}
}
#[tokio::test]
async fn every_name_of_a_term_finds_its_statements() {
    let turtle = format!(":a {SAME} :z . :p {SAME} :same . :z :p 05 . :b :q :z .");
    let (storage, mut store) = open(&turtle).await;
    equate(&mut store).await;
    let data = Data::of(storage, &mut store.graph).await;
    let count = async |query: &str, constant: &str, starts: &[&str]| {
        let constants = variables(&["fixed"]).into_iter().zip([node(constant)]);
        let prebound = Prebound {
            columns: variables(&["this"]),
            constants: constants.collect(),
            ..Prebound::default()
        };
        let plan = prepared(query, &prebound).unwrap();
        let starts: Vec<_> = starts.iter().map(|start| vec![node(start)]).collect();
        let found = data.select(&plan, 1, &starts).await;
        found
            .into_iter()
            .map(|(place, _)| place)
            .collect::<Vec<_>>()
    };
    // Those from outside, for each start and for all.
    let query = "SELECT ?v { $this :p ?v }";
    assert_eq!(count(query, "1", &[":a", ":z", ":b"]).await, [0, 1]);
    let query = "SELECT ?v { ?v :q $fixed }";
    assert_eq!(count(query, ":a", &[":b"]).await, [0]);
    assert_eq!(count(query, ":z", &[":b"]).await, [0]);
    let query = "SELECT ?v { ?v $fixed $this }";
    assert_eq!(
        count(query, ":same", &["5", "05", "5.0", "6"]).await,
        [0, 1, 2]
    );
    // Those that the query names, also in a path and in a table.
    for name in [":a", ":z"] {
        let query = format!("SELECT ?v {{ {name} :same 5 . ?v :q {name} }}");
        assert_eq!(count(&query, "1", &[":b"]).await, [0], "{name}");
        let query =
            format!("SELECT ?v {{ VALUES ?n {{ {name} }} $this :q/:same+ ?v . $this :q ?n }}");
        assert_eq!(count(&query, "1", &[":b"]).await, [0], "{name}");
    }
    // And those that it calculates.
    let query = "SELECT ?v { BIND(2 + 3 AS ?n) ?v :p ?n }";
    assert_eq!(count(query, "1", &[":b"]).await, [0]);
}
/// Reason over literals after a query, and count the facts.
async fn counted(query: Option<&str>) -> (Option<String>, String) {
    let (storage, mut store) = open(&format!(":a :p 1 . :b :p 2 . :b {SAME} :z .")).await;
    let mut solutions = None;
    if let Some(query) = query {
        let data = Data::of(storage.clone(), &mut store.graph).await;
        let plan = prepared(query, &Prebound::default()).unwrap();
        let starts = data.starts(0, &[vec![]]).await;
        solutions = Some(
            Solutions::of(&plan, &data.statements, starts)
                .await
                .unwrap(),
        );
    }
    let source = store.snapshot().await.unwrap();
    let integer = RdfMappedDatatype::Selected(RdfSelectedDatatype::Xsd(XsdDatatype::Integer));
    let class = "http://www.w3.org/2001/XMLSchema#integer";
    let typing = LiteralTyping {
        source: &source,
        rdf_type: store.resolve_iri(TYPE).await.unwrap(),
        classes: vec![(integer, store.resolve_iri(class).await.unwrap())],
        tolerant: true,
    };
    assert_eq!(store.type_literals(typing).await.unwrap(), Some(2));
    equate(&mut store).await;
    store.graph.complete().await.unwrap();
    let results = storage.finish().await.unwrap();
    let statistics = format!("{:?}", results.statistics().await.unwrap());
    let Some(solutions) = solutions else {
        return (None, statistics);
    };
    // Nothing is left of the evaluation, and the run is over.
    let mut rows = solutions.read();
    let mut block = rows.next().await.unwrap().unwrap();
    let made = Id::from_number(block.next().unwrap()[1]);
    let text = storage.0.lexicon.text(made).await.unwrap();
    (Some(text), statistics)
}
#[tokio::test]
async fn calculated_terms_can_be_read_later_and_are_no_facts() {
    let (_, without) = counted(None).await;
    for (query, expected) in [
        ("SELECT ?x { BIND(CONCAT(\"a\", \"b\") AS ?x) }", "\"ab\""),
        (
            "SELECT ?x { :a :p ?v BIND(?v + 41 AS ?x) }",
            "\"42\"^^<http://www.w3.org/2001/XMLSchema#integer>",
        ),
        (
            "SELECT ?x { BIND(TRIPLE(:new, :p, 7) AS ?x) }",
            "<<( <http://example.org/new> <http://example.org/p> \
             \"7\"^^<http://www.w3.org/2001/XMLSchema#integer> )>>",
        ),
    ] {
        let (made, counts) = counted(Some(query)).await;
        assert_eq!(made.as_deref(), Some(expected));
        assert_eq!(counts, without, "{query}");
    }
}
