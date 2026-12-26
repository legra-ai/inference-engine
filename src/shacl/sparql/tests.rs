use super::{Ignored, IgnoredReason, QueryConstraint, QueryKind};
use crate::{
    shacl::{
        IllFormed, ShapeError, ShapeProblem, Shapes, ShapesGraph,
        reader::Reader,
        tests::{blank, graph, iri, term},
    },
    sparql_syntax::{
        Variable,
        query::{PathVariable, QueryError},
    },
};
use oxttl::TurtleParser;
use rdf_structural_model::{Literal, Term};
use shacl_structural_model::Severity;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

fn read(turtle: &str) -> Shapes {
    Reader::new(&graph(turtle))
        .and_then(|reader| reader.read())
        .unwrap_or_else(|error| panic!("{error}\n{turtle}"))
}
fn error(turtle: &str) -> ShapeError {
    match Reader::new(&graph(turtle)).and_then(|reader| reader.read()) {
        Err(error) => error,
        Ok(shapes) => panic!("{shapes:?}\n{turtle}"),
    }
}
fn queries(turtle: &str) -> Vec<QueryConstraint> {
    let shapes = read(turtle);
    shapes
        .iter()
        .flat_map(|shape| shape.queries().to_vec())
        .collect()
}
fn messages(constraint: &QueryConstraint) -> Vec<&str> {
    let messages = constraint.messages.iter();
    messages.map(|message| message.literal.lexical()).collect()
}
fn names(constraint: &QueryConstraint) -> [String; 3] {
    let prebound = &constraint.prebound;
    let constants = prebound.constants.iter();
    let constants: Vec<_> = constants
        .map(|(variable, value)| match value {
            Term::Literal(value) => format!("{}={}", variable.name(), value.lexical()),
            other => format!("{}={other:?}", variable.name()),
        })
        .collect();
    let of = |variables: &[Variable]| {
        let names: Vec<_> = variables.iter().map(|variable| variable.name()).collect();
        names.join(" ")
    };
    [
        of(&prebound.columns),
        constants.join(" "),
        of(&prebound.unbound),
    ]
}

/// A component with an optional parameter and all three kinds of validators.
const COMPONENT: &str = ":C a sh:ConstraintComponent ; sh:message \"component\" ;
    sh:parameter [ sh:path :most ], [ sh:path :lang ; sh:optional true ] ;
    sh:nodeValidator [ sh:select \"SELECT $this WHERE { $this ?p $most }\" ; sh:message \"node\" ] ;
    sh:propertyValidator [ sh:select \"SELECT $this ?value WHERE { $this $PATH ?value }\" ] ;
    sh:validator [ sh:ask \"ASK { FILTER ($value < $most) }\" ] . ";

#[test]
fn a_constraint_of_a_shape() {
    let all = queries(
        ":S sh:targetNode :a ; sh:message \"shape\" ; sh:sparql :Q, :Off .
         :Q sh:select \"SELECT $this WHERE { $this a ?type }\" ;
            sh:severity sh:Warning ; sh:message \"{?type}\" .
         :Off sh:select \"no query\" ; sh:deactivated true .",
    );
    let [only] = &all[..] else { panic!("{all:?}") };
    assert_eq!(only.source, Some(iri("http://example.org/Q")));
    assert!(
        only.component
            .as_str()
            .ends_with("#SPARQLConstraintComponent")
    );
    assert_eq!(only.kind, QueryKind::Solutions);
    assert_eq!(only.severity, Some(Severity::Warning));
    assert_eq!(messages(only), ["{?type}"]);
    assert_eq!(only.prebound.path, PathVariable::Predicate);
}
#[test]
fn messages_are_filled_for_each_result() {
    let all = queries(
        ":S sh:targetNode :a ; sh:sparql [ sh:select \"SELECT $this ?a ?b WHERE { ?a ?b $this }\" ;
           sh:message \"1:{?a} {$b} {?c}\", \"é {?a}\"@nl ] .",
    );
    let (a, b) = (
        Term::literal(Literal::string("2:x")),
        iri("http://example.org/b"),
    );
    let value = |variable: &Variable| match variable.name() {
        "a" => Some(&a),
        "b" => Some(&b),
        _ => None,
    };
    assert!(all[0].has_values_in_messages());
    let found = all[0].messages_from(&all[0].filled(value));
    let texts: Vec<_> = found.iter().map(Literal::lexical).collect();
    assert_eq!(texts, ["1:2:x <http://example.org/b> {?c}", "é 2:x"]);
    let written = all[0]
        .messages
        .iter()
        .map(|message| message.literal.metadata());
    assert!(found.iter().map(Literal::metadata).eq(written));
    // One that a solution has itself.
    let own = Literal::string("3:abc");
    assert_eq!(all[0].messages_from(&own), std::slice::from_ref(&own));
}
#[test]
fn the_path_of_a_property_shape_is_in_its_queries() {
    let all = queries(
        ":S sh:targetNode :a ; sh:path ( :p [ sh:inversePath :q ] ) ;
           sh:sparql [ sh:select \"SELECT $this ?value WHERE { $this $PATH ?value }\" ] .",
    );
    assert!(matches!(all[0].prebound.path, PathVariable::Path(_)));
}
#[test]
fn the_kind_of_shape_decides_the_validator() {
    let node = queries(&format!("{COMPONENT} :S sh:targetNode :a ; :most 3 ."));
    assert_eq!((node.len(), node[0].kind), (1, QueryKind::Solutions));
    assert_eq!(messages(&node[0]), ["node"]);
    let [columns, constants, unbound] = names(&node[0]);
    assert_eq!((&*columns, &*unbound), ("this", "lang"));
    assert!(constants == "most=3", "{constants}");

    let property =
        format!("{COMPONENT} :S sh:targetNode :a ; sh:path :p ; :most 3 ; :lang \"en\" .");
    let property = queries(&property);
    assert_eq!(messages(&property[0]), ["component"]);
    assert_eq!(names(&property[0])[2], "");

    let general = COMPONENT.replace("nodeValidator", "other");
    let general = general.replace("sh:other", ":other");
    let general = queries(&format!("{general} :S sh:targetNode :a ; :most 3 ."));
    assert_eq!(general[0].kind, QueryKind::Values);
    assert_eq!(names(&general[0])[0], "this value");
}
#[test]
fn each_value_of_an_only_parameter_is_a_constraint() {
    let component = ":C a sh:ConstraintComponent ; sh:parameter [ sh:path :no ] ;
        sh:validator [ sh:ask \"ASK { FILTER ($value != $no) }\" ] . ";
    let all = queries(&format!(
        "{component} :S sh:targetNode :a ; :no 1, 2, 3 {{| sh:deactivated true |}} ."
    ));
    assert_eq!(all.len(), 2);
}
#[test]
fn what_has_no_effect_is_known() {
    let ignored = |turtle: &str| read(turtle).ignored().to_vec();
    let expected = |reason| {
        vec![Ignored {
            shape: iri("http://example.org/S"),
            component: "http://example.org/C".parse().unwrap(),
            reason,
        }]
    };
    let incomplete = ignored(&format!("{COMPONENT} :S sh:targetNode :a ; :lang \"en\" ."));
    let most = "http://example.org/most".parse().unwrap();
    assert_eq!(incomplete, expected(IgnoredReason::Incomplete(most)));

    let only_property = ":C a sh:ConstraintComponent ; sh:parameter [ sh:path :no ] ;
        sh:propertyValidator [ sh:select \"SELECT $this WHERE { $this $PATH $no }\" ] . ";
    let without = ignored(&format!("{only_property} :S sh:targetNode :a ; :no 1 ."));
    assert_eq!(without, expected(IgnoredReason::NoValidator));
}
#[test]
fn a_component_that_nothing_uses_is_not_checked() {
    let shapes = read(
        ":C a sh:ConstraintComponent ; sh:validator [ sh:ask \"no\" ] . :S sh:targetNode :a .",
    );
    assert_eq!((shapes.len(), shapes.ignored().len()), (1, 0));
}
#[test]
fn what_is_not_well_formed_is_refused() {
    let with = |rest: &str| format!(":S sh:targetNode :a ; sh:sparql {rest} .");
    for (turtle, reason) in [
        (with("\"text\""), IllFormed::NoNode),
        (with("[]"), IllFormed::Missing),
        (with("[ sh:select \"ASK {}\" ]"), IllFormed::QueryForm),
        (
            with("[ sh:select \"SELECT ?a WHERE { ?a ?b ?c }\" ]"),
            IllFormed::NoFocusNode,
        ),
        (
            ":S sh:targetNode :a ; sh:select \"SELECT $this {}\" .".to_owned(),
            IllFormed::NoConstraint,
        ),
        (
            format!("{COMPONENT} :S sh:targetNode :a ; :most 3, 4 ."),
            IllFormed::SeveralValues,
        ),
    ] {
        assert_eq!(
            error(&turtle).problem(),
            &ShapeProblem::IllFormed(reason),
            "{turtle}"
        );
    }
}
#[test]
fn a_query_that_cannot_be_used_is_refused() {
    let problem = |query: &str| {
        let turtle = format!(":S sh:targetNode :a ; sh:sparql [ sh:select \"{query}\" ] .");
        match error(&turtle).problem() {
            ShapeProblem::Constraint(error) => (**error).clone(),
            other => panic!("{other:?}"),
        }
    };
    assert!(matches!(
        problem("SELECT $this WHERE {"),
        QueryError::Syntax(_)
    ));
    let minus = problem("SELECT $this WHERE { $this ?p ?o MINUS { $this ?p 1 } }");
    assert!(matches!(minus, QueryError::Minus { .. }), "{minus:?}");
    let bound = problem("SELECT (1 AS $this) WHERE { }");
    assert!(matches!(bound, QueryError::Prebound { .. }), "{bound:?}");
}

const BASE: &str = "http://w3c.test/";
const SHT: &str = "http://www.w3.org/ns/shacl-test#";

fn turtle_files(folder: &Path, into: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            turtle_files(&path, into);
        } else if path.extension().is_some_and(|extension| extension == "ttl") {
            into.push(path);
        }
    }
}
/// The statements of a file of the W3C suites.
fn statements(root: &Path, name: &str) -> Vec<[Term; 3]> {
    let text = std::fs::read(root.join(name)).unwrap();
    let parser = TurtleParser::new().lenient();
    let parser = parser.with_base_iri(format!("{BASE}{name}")).unwrap();
    let triples = parser.for_slice(&text).map(|triple| {
        let triple = triple.unwrap();
        let subject = match triple.subject {
            oxrdf::NamedOrBlankNode::NamedNode(node) => iri(node.as_str()),
            oxrdf::NamedOrBlankNode::BlankNode(node) => blank(&node),
        };
        [subject, iri(triple.predicate.as_str()), term(triple.object)]
    });
    triples.collect()
}
/// The shapes of each W3C case are read, or refused if the case wants a failure.
#[test]
fn the_shapes_of_the_w3c_cases_are_read() {
    /// The query of these is fine, and a solution of it says that there is a failure.
    const BY_SOLUTIONS: [&str; 2] = [
        "1.2/node/sparql-failure-001",
        "1.2/scope-interactions/solution-declared-failure/manifest",
    ];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shacl-sparql");
    let listed = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
    let (later, changed) = (listed("later.txt"), listed("changed.txt"));
    let first_words = |text: &str| -> BTreeSet<String> {
        let words = text.lines().filter_map(|line| line.split(' ').next());
        words.map(str::to_owned).collect()
    };
    let mut expected = first_words(&later);
    expected.extend(first_words(&changed));
    expected.extend(BY_SOLUTIONS.map(str::to_owned));

    let mut files = Vec::new();
    turtle_files(&root, &mut files);
    let [shapes_graph, failure] =
        ["shapesGraph", "Failure"].map(|name| iri(&format!("{SHT}{name}")));
    let (mut others, mut cases) = (BTreeSet::new(), 0);
    for path in &files {
        let name = path.strip_prefix(&root).unwrap().to_str().unwrap();
        let name = name.replace('\\', "/");
        let file = statements(&root, &name);
        let shapes = file
            .iter()
            .find(|[_, property, _]| *property == shapes_graph);
        let Some([_, _, Term::Iri(shapes)]) = shapes else {
            continue;
        };
        cases += 1;
        let mut graph = ShapesGraph::default();
        for [s, p, o] in statements(&root, shapes.as_str().strip_prefix(BASE).unwrap()) {
            let Term::Iri(p) = p else { unreachable!() };
            graph.insert(s, p, o).unwrap();
        }
        let wants_failure = file.iter().any(|[.., object]| *object == failure);
        if Reader::new(&graph)
            .and_then(|reader| reader.read())
            .is_err()
            != wants_failure
        {
            others.insert(name.trim_end_matches(".ttl").to_owned());
        }
    }
    assert_eq!(others, expected);
    assert!(cases > 100, "{cases}");
}
