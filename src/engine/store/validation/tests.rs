//! Validation of small graphs, and of random ones against a plain evaluation.
mod inputs;
mod known;
mod lists;
mod matching;
mod plain;
mod queries;
mod random;
mod reifiers;
mod w3c;
use super::{Basis, Hierarchy, ShapeResults, Validator, results::Violation};
use crate::{
    engine::{
        Settings,
        delivery::Nowhere,
        id::GraphId,
        rdf::BlankLabels,
        store::{EncodedTerm, Handle},
    },
    shacl::{
        Borrowed as _, ReadablePath, ShapeError, Shapes, ShapesGraph,
        tests::{PREFIXES, blank, iri, term},
    },
};
use oxttl::TurtleParser;
use rdf_structural_model::Term;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub(in crate::engine::store) type Triple = [Term; 3];

pub(in crate::engine::store) fn triples(turtle: &str) -> Vec<Triple> {
    let text = format!("{PREFIXES}{turtle}");
    let triples = TurtleParser::new().for_slice(&text).map(|triple| {
        let triple = triple.unwrap();
        let subject = match triple.subject {
            oxrdf::NamedOrBlankNode::NamedNode(node) => iri(node.as_str()),
            oxrdf::NamedOrBlankNode::BlankNode(node) => blank(&node),
        };
        [subject, iri(triple.predicate.as_str()), term(triple.object)]
    });
    triples.collect()
}
fn shapes(triples: &[Triple]) -> Shapes {
    let mut graph = ShapesGraph::default();
    for [s, p, o] in triples {
        let Term::Iri(p) = p else { panic!("{p:?}") };
        graph.insert(s.clone(), p.clone(), o.clone()).unwrap();
    }
    Shapes::read(&graph).unwrap()
}
pub(in crate::engine::store) fn text(term: &Term) -> String {
    let settings = Settings::default();
    let encoded = EncodedTerm::new(&term.borrowed(), BlankLabels::Kept, settings.terms);
    encoded.unwrap().text
}

/// The shape, the constraint with the path, the graph, the focus node and the value.
type Found = (Term, String, Option<String>, String, Option<String>);

/// A store with some triples in the default graph and in named ones.
pub(in crate::engine::store) async fn load(
    settings: Settings,
    graphs: &[(Option<&str>, &[Triple])],
) -> Handle {
    let limits = settings.terms;
    let storage = Handle::open(settings, || Ok(Arc::new(Nowhere))).unwrap();
    let (sender, batches) = tokio::sync::mpsc::channel(1);
    let loading = tokio::spawn({
        let storage = storage.clone();
        async move { storage.load(batches).await }
    });
    for (name, triples) in graphs {
        for triples in triples.chunks(500) {
            let mut batch = storage.batch();
            let name = name.map(|name| batch.encoded(&EncodedTerm::iri(name).unwrap()).unwrap());
            for triple in triples {
                let triple = triple.each_ref().map(|term| {
                    let term = EncodedTerm::new(&term.borrowed(), BlankLabels::Kept, limits);
                    batch.encoded(&term.unwrap()).unwrap()
                });
                batch.state(triple, name);
            }
            sender.send(tokio::spawn(async { batch })).await.unwrap();
        }
    }
    drop(sender);
    loading.await.unwrap().unwrap();
    storage
}
async fn try_validate_all(
    storage: &Handle,
    shapes: &Shapes,
    hierarchy: Hierarchy,
) -> Result<ShapeResults, ShapeError> {
    let shapes = Arc::new(shapes.clone());
    let validator = Validator::new(storage.clone(), shapes, hierarchy, Basis::Stated);
    validate_with(storage, validator.await.unwrap()).await
}
async fn validate_with(storage: &Handle, validator: Validator) -> Result<ShapeResults, ShapeError> {
    let mut last: Option<GraphId> = None;
    while let Some(mut graph) = storage.next_graph(last).await.unwrap() {
        let (view, _) = graph.view().await.unwrap();
        validator.validate(&mut graph, &view).await.unwrap();
        last = Some(graph.name);
    }
    validator.finish().await.unwrap()
}
async fn validate_all(storage: &Handle, shapes: &Shapes, hierarchy: Hierarchy) -> ShapeResults {
    try_validate_all(storage, shapes, hierarchy).await.unwrap()
}
async fn validate(
    settings: Settings,
    graphs: &[(Option<&str>, &[Triple])],
    shapes: &Shapes,
) -> BTreeMap<Found, u64> {
    let storage = load(settings, graphs).await;
    let results = validate_all(&storage, shapes, Hierarchy::default()).await;
    found_in(&results).await
}
async fn found_in(results: &ShapeResults) -> BTreeMap<Found, u64> {
    let mut reader = results.read();
    let mut found = BTreeMap::new();
    while let Some(result) = reader.next().await.unwrap() {
        let times = result.times();
        let path = result.path();
        let path = path.map_or_else(String::new, |path| ReadablePath(&path).to_string());
        let constraint = match result.constraint() {
            Violation::Core(constraint) => format!("{constraint:?} {path}"),
            Violation::Query(query) => format!("{query:?} {path}"),
        };
        let key = (
            result.shape().id().clone(),
            constraint,
            result.graph,
            result.focus,
            result.value,
        );
        assert_eq!(found.insert(key, times), None);
    }
    assert_eq!(results.len(), found.len() as u64);
    found
}

fn shapes_of(turtle: &str) -> Shapes {
    shapes(&triples(turtle))
}

/// The focus nodes and values of the results, for a shape with one constraint.
async fn check(shape: &str, data: &str) -> Vec<String> {
    let shapes = shapes(&triples(shape));
    let data = triples(data);
    let found = validate(Settings::default(), &[(None, &data)], &shapes).await;
    let short = |text: String| text.replace("http://example.org/", "");
    let results = found.into_keys().map(|(.., focus, value)| match value {
        Some(value) => format!("{} {}", short(focus), short(value)),
        None => short(focus),
    });
    results.collect()
}

#[tokio::test]
async fn every_target_finds_its_nodes() {
    let data = ":a a :C ; :p :b . :c a :D . :D rdfs:subClassOf :C . :E rdfs:subClassOf :D .
        :e a :E ; :p 1 . :D rdfs:subClassOf :D . _:x :p :a .";
    for (target, expected) in [
        (
            "sh:targetNode :a, :nowhere, 5",
            vec![
                "\"5\"^^<http://www.w3.org/2001/XMLSchema#integer>",
                "<a>",
                "<nowhere>",
            ],
        ),
        ("sh:targetClass :C", vec!["<a>", "<c>", "<e>"]),
        ("sh:targetClass :D", vec!["<c>", "<e>"]),
        ("sh:targetClass :Nothing", vec![]),
        ("sh:targetSubjectsOf :p", vec!["<a>", "<e>", "_:x"]),
        (
            "sh:targetObjectsOf :p",
            vec![
                "\"1\"^^<http://www.w3.org/2001/XMLSchema#integer>",
                "<a>",
                "<b>",
            ],
        ),
        ("sh:targetObjectsOf :nothing", vec![]),
        (
            "sh:targetNode :a ; sh:targetClass :C",
            vec!["<a>", "<c>", "<e>"],
        ),
    ] {
        let shape = format!(":S sh:path :q ; sh:minCount 1 ; {target} .");
        let mut found = check(&shape, data).await;
        for found in &mut found {
            // The labels of blank nodes come from the parser.
            if found.starts_with("_:") {
                *found = "_:x".to_owned();
            }
        }
        assert_eq!(found, expected, "{target}");
    }
}

#[tokio::test]
async fn every_constraint_finds_the_values_that_break_it() {
    let data = ":a :p 1, 2, \"x\", :b . :b a :C . :n :q 1 .";
    let all = |constraint: &str| format!(":S sh:targetNode :a, :n ; sh:path :p ; {constraint} .");
    let one = "\"1\"^^<http://www.w3.org/2001/XMLSchema#integer>";
    let two = "\"2\"^^<http://www.w3.org/2001/XMLSchema#integer>";
    let [one, two, b, x] = [one, two, "<b>", "\"x\""].map(|value| format!("<a> {value}"));
    let (a, n) = ("<a>".to_owned(), "<n>".to_owned());
    for (constraint, expected) in [
        ("sh:minCount 4", vec![&n]),
        ("sh:minCount 0", vec![]),
        ("sh:maxCount 3", vec![&a]),
        ("sh:maxCount 4", vec![]),
        ("sh:hasValue 1", vec![&n]),
        ("sh:hasValue 3", vec![&a, &n]),
        ("sh:in ( 1 :b 7 )", vec![&two, &x]),
        ("sh:class :C", vec![&one, &two, &x]),
        ("sh:class ( :A :C )", vec![&one, &two, &x]),
        ("sh:class :A", vec![&one, &two, &x, &b]),
        ("sh:datatype xsd:integer", vec![&x, &b]),
        ("sh:nodeKind sh:IRI", vec![&one, &two, &x]),
        ("sh:maxInclusive 1", vec![&two, &x, &b]),
        ("sh:minLength 2", vec![&one, &two, &x]),
        ("sh:pattern \"^[1x]\"", vec![&two, &b]),
    ] {
        assert_eq!(
            check(&all(constraint), data).await,
            expected
                .into_iter()
                .cloned()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>(),
            "{constraint}"
        );
    }
}

#[tokio::test]
async fn literals_with_the_same_value_stay_apart() {
    let shape = ":S sh:targetNode :a ; sh:path :p ;";
    let data = ":a :p 1, 01, 1.0 .";
    assert_eq!(
        check(&format!("{shape} sh:maxCount 2 ."), data).await,
        ["<a>"]
    );
    assert_eq!(
        check(&format!("{shape} sh:in ( 1 ) ."), data).await.len(),
        2
    );
    assert_eq!(
        check(&format!("{shape} sh:hasValue 001 ."), data).await,
        ["<a>"]
    );
}

#[tokio::test]
async fn an_ill_typed_literal_has_no_datatype() {
    let shape = ":S sh:targetNode :a ; sh:path :p ; sh:datatype xsd:integer .";
    let found = check(shape, ":a :p 1, \"x\"^^xsd:integer, \"1\"^^xsd:byte .").await;
    assert_eq!(found.len(), 2, "{found:?}");
}

#[tokio::test]
async fn values_are_focus_nodes_of_nested_shapes() {
    let shape = ":S sh:targetClass :P ; sh:property :A .
        :A sh:path :address ; sh:property :Z . :Z sh:path :zip ; sh:minCount 1 .";
    let data = ":p a :P ; :address :h, :i . :q a :P ; :address :h . :i :zip 1 . :k a :K .";
    // The house of both is one result.
    assert_eq!(check(shape, data).await, ["<h>"]);
    // The values of a node shape are the nodes.
    let shape = ":S sh:targetClass :P ; sh:property [ sh:path :zip ; sh:minCount 1 ] .";
    assert_eq!(check(shape, data).await, ["<p>", "<q>"]);
}

#[tokio::test]
async fn graphs_have_nothing_to_do_with_each_other() {
    let shape = triples(
        ":S sh:targetClass :C ; sh:property [ sh:path :p ; sh:minCount 1 ] . :E rdfs:subClassOf :C .",
    );
    let shapes = shapes(&shape);
    let [first, second, third] = [
        ":a a :C . :D rdfs:subClassOf :C .",
        ":a :p 1 . :b a :D .",
        ":c a :C . :e a :E .",
    ]
    .map(triples);
    let graphs = [
        (None, &first[..]),
        (Some("urn:g"), &second[..]),
        (Some("urn:h"), &third[..]),
    ];
    let found = validate(Settings::default(), &graphs, &shapes).await;
    let found: Vec<_> = found
        .into_iter()
        .map(|((_, _, graph, focus, _), _)| (graph, focus))
        .collect();
    let node = |name: &str| format!("<http://example.org/{name}>");
    // The shapes graph tells what is below a class, too; another graph does not.
    let expected = [
        (None, node("a")),
        (Some("<urn:h>".to_owned()), node("c")),
        (Some("<urn:h>".to_owned()), node("e")),
    ];
    assert_eq!(found, expected);
}

#[tokio::test]
async fn each_set_of_classes_has_its_own_hierarchy() {
    let data = ":a a :C1 . :b a :C2 . :c a :C3 . :d a :C0 .
        :C1 rdfs:subClassOf :C2 . :C2 rdfs:subClassOf :C3 . :C3 rdfs:subClassOf :C1, :C0 .";
    for order in [[0, 1, 2, 3], [3, 2, 1, 0], [2, 0, 3, 1]] {
        let shapes = order
            .map(|class| format!(":S{class} sh:targetClass :C{class} ; sh:nodeKind sh:Literal ."));
        // The first class has everything, and the others all but one node.
        let shapes = shapes_of(&shapes.concat());
        let found = validate(Settings::default(), &[(None, &triples(data))], &shapes).await;
        assert_eq!(found.len(), 13, "{order:?}");
    }
}

#[tokio::test]
async fn nodes_can_name_their_shapes() {
    let shape = ":S sh:property [ sh:path :p ; sh:minCount 1 ] . :T sh:targetNode :nothing .";
    let data = ":a sh:shape :S . :b sh:shape :S ; :p 1 . :c sh:shape :Unknown . :d :shape :S .";
    assert_eq!(check(shape, data).await, ["<a>"]);
}

#[tokio::test]
async fn a_nested_shape_counts_each_way_to_a_node() {
    // Two ways to :m for each of two targets, and :m is a target itself, by two declarations.
    let shape = ":S sh:targetNode :a, :b ; sh:property :P, :Q .
        :P sh:path :p ; sh:property :R . :Q sh:path :q ; sh:property :R .
        :R sh:path :r ; sh:minCount 1 ; sh:targetNode :m ; sh:targetSubjectsOf :m .
        :m :m :m .";
    let data = triples(":a :p :m ; :q :m . :b :p :m ; :q :m . :m :m :m .");
    let shapes = shapes_of(shape);
    let found = validate(Settings::default(), &[(None, &data)], &shapes).await;
    assert_eq!(found.into_values().collect::<Vec<_>>(), [5]);
}

#[tokio::test]
async fn shapes_without_nodes_take_no_task() {
    let shape = |number| {
        // One of them has a target.
        let class = if number == 50 { "C" } else { "None" };
        format!(
            ":S{number} sh:targetClass :{class}{number} ;
                sh:property [ sh:path :p ; sh:minCount 1 ] .\n"
        )
    };
    let shapes = shapes_of(&(0..100).map(shape).collect::<String>());
    let data = triples(":a a :C50 .");
    let storage = load(Settings::default(), &[(None, &data)]).await;
    let results = validate_all(&storage, &shapes, Hierarchy::default()).await;
    assert_eq!(found_in(&results).await.len(), 1);
    let checks = &storage.0.env.checks;
    assert_eq!(checks.load(std::sync::atomic::Ordering::Relaxed), 2);
}
