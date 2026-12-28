use super::{
    Borrowed as _, Count, Entailment, IllFormed, Shape, ShapeError, ShapeProblem, ShapeTarget,
    Shapes, ShapesGraph, ValueTest,
};
use oxttl::TurtleParser;
use rdf_structural_model::{BaseDirection, BlankNodeId, LanguageTag, Literal, Term, Triple};
use shacl_structural_model::{Component, Severity};

pub(crate) const PREFIXES: &str = "@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
@prefix : <http://example.org/> .
";

pub(crate) fn iri(text: &str) -> Term {
    Term::iri(text.parse().unwrap())
}
pub(crate) fn term(node: oxrdf::Term) -> Term {
    match node {
        oxrdf::Term::NamedNode(node) => iri(node.as_str()),
        oxrdf::Term::BlankNode(node) => blank(&node),
        oxrdf::Term::Literal(literal) => Term::literal(literal.language().map_or_else(
            || {
                let datatype = literal.datatype().as_str().parse().unwrap();
                Literal::typed(literal.value(), datatype).unwrap()
            },
            |tag| {
                let tag = LanguageTag::try_new(tag.to_owned()).unwrap();
                let direction = match literal.direction() {
                    None => return Literal::language_tagged(literal.value(), tag),
                    Some(oxrdf::BaseDirection::Ltr) => BaseDirection::Ltr,
                    Some(oxrdf::BaseDirection::Rtl) => BaseDirection::Rtl,
                };
                Literal::directional(literal.value(), tag, direction)
            },
        )),
        oxrdf::Term::Triple(triple) => {
            let subject = match triple.subject {
                oxrdf::NamedOrBlankNode::NamedNode(node) => iri(node.as_str()),
                oxrdf::NamedOrBlankNode::BlankNode(node) => blank(&node),
            };
            let predicate = triple.predicate.as_str().parse().unwrap();
            let subject = subject.try_into().unwrap();
            Term::Triple(Box::new(Triple::new(
                subject,
                predicate,
                term(triple.object),
            )))
        }
    }
}
pub(crate) fn blank(node: &oxrdf::BlankNode) -> Term {
    let scope = "http://example.org/file".parse().unwrap();
    Term::BlankNode(BlankNodeId::try_new(scope, node.as_str().to_owned()).unwrap())
}
pub(crate) fn graph(turtle: &str) -> ShapesGraph {
    let mut graph = ShapesGraph::default();
    for triple in TurtleParser::new().for_slice(&format!("{PREFIXES}{turtle}")) {
        let triple = triple.unwrap();
        let subject = match triple.subject {
            oxrdf::NamedOrBlankNode::NamedNode(node) => iri(node.as_str()),
            oxrdf::NamedOrBlankNode::BlankNode(node) => blank(&node),
        };
        let predicate = triple.predicate.as_str().parse().unwrap();
        graph
            .insert(subject, predicate, term(triple.object))
            .unwrap();
    }
    graph
}
fn read(turtle: &str) -> Shapes {
    Shapes::read(&graph(turtle)).unwrap_or_else(|error| panic!("{error}\n{turtle}"))
}
fn error(turtle: &str) -> ShapeError {
    match Shapes::read(&graph(turtle)) {
        Err(error) => error,
        Ok(shapes) => panic!("{shapes:?}\n{turtle}"),
    }
}
fn only(turtle: &str) -> Shape {
    let shapes = read(turtle);
    assert_eq!(shapes.len(), 1, "{turtle}");
    shapes.iter().next().unwrap().clone()
}

#[test]
fn a_shape_with_a_property() {
    let shapes = read(
        ":S a sh:NodeShape ; sh:targetClass :Person ; sh:property [
           sh:path :name ; sh:minCount 1 ; sh:maxCount 2 ; sh:datatype xsd:string ;
           sh:severity sh:Warning ; sh:message \"A name\", \"Een naam\"@nl ; sh:order 1 ] .",
    );
    assert_eq!(shapes.len(), 2);
    let shape = shapes.iter().find(|shape| shape.path().is_none()).unwrap();
    let person = "http://example.org/Person".parse().unwrap();
    assert_eq!(shape.targets(), [ShapeTarget::Class(person)]);
    assert_eq!(shape.severity(), &Severity::Violation);
    assert_eq!(shape.properties().len(), 1);
    let name = shapes.get(shape.properties()[0]);
    assert_eq!(name.path().unwrap().to_string(), "name");
    assert_eq!(name.severity(), &Severity::Warning);
    assert_eq!(name.messages().len(), 2);
    let kinds: Vec<_> = name
        .constraints()
        .iter()
        .map(Component::kind_name)
        .collect();
    assert_eq!(kinds, ["datatype", "minCount", "maxCount"]);
}

#[test]
fn every_supported_constraint_is_read() {
    let shape = only(
        ":S sh:path :p ; sh:targetNode :a, 1 ; sh:targetSubjectsOf :q ; sh:targetObjectsOf :r ;
           sh:class :A, :B ; sh:nodeKind ( sh:IRI sh:Literal ) ; sh:minExclusive 1 ;
           sh:minInclusive 2 ; sh:maxExclusive 3 ; sh:maxInclusive 4 ; sh:minLength 1 ;
           sh:maxLength 9 ; sh:pattern \"^a\" ; sh:flags \"i\" ; sh:hasValue :v ;
           sh:in ( :v 1 \"x\"@en ) ; sh:datatype ( xsd:string rdf:langString ) .",
    );
    assert_eq!(shape.targets().len(), 4);
    assert_eq!(shape.constraints().len(), 13);
    let pattern = shape.constraints().iter().find_map(|found| match found {
        Component::Pattern { pattern, .. } => Some(pattern),
        _ => None,
    });
    assert!(pattern.unwrap().matches("ABC"));
    let members = shape.constraints().iter().find_map(|found| match found {
        Component::In(members) => Some(members.len()),
        _ => None,
    });
    assert_eq!(members, Some(3));
}

#[test]
fn what_makes_a_shape() {
    assert!(read(":a :b :c . :c sh:name \"no shape\" . :d sh:path :p .").is_empty());
    assert_eq!(read(":S sh:minLength 1 .").len(), 1);
    assert_eq!(
        read(":S a :Mine . :Mine rdfs:subClassOf :Other . :Other rdfs:subClassOf sh:NodeShape .")
            .len(),
        1
    );
    // A shape and a class at once is for its own instances.
    for types in [
        "sh:NodeShape, rdfs:Class",
        "sh:ShapeClass",
        "sh:NodeShape, :Meta",
    ] {
        let shape = only(&format!(
            ":S a {types} . :Meta rdfs:subClassOf rdfs:Class ."
        ));
        let class = "http://example.org/S".parse().unwrap();
        assert_eq!(shape.targets(), [ShapeTarget::Class(class)], "{types}");
    }
}

#[test]
fn deactivated_shapes_are_left_out() {
    let shapes = read(
        ":S sh:targetNode :a ; sh:property :P . :P sh:path :p ; sh:minCount 1 ;
           sh:deactivated true .
         :T sh:targetNode :a ; sh:deactivated true ; sh:not :S .",
    );
    assert_eq!(shapes.len(), 1);
    assert!(shapes.iter().next().unwrap().properties().is_empty());
    assert_eq!(read(":S sh:minLength 1 ; sh:deactivated false .").len(), 1);
}

#[test]
fn a_constraint_can_have_its_own_severity_and_messages() {
    let shape = only(
        ":S sh:severity sh:Warning ; sh:message \"all\" ;
           sh:minLength 1 {| sh:severity sh:Info |} ;
           sh:class :A, :B {| sh:message \"no B\" |} ;
           sh:pattern \"a\" ; sh:flags \"i\" {| sh:severity sh:Violation ; sh:message \"no a\" |} .",
    );
    let stated = shape.constraints().iter().enumerate();
    let mut stated: Vec<_> = stated
        .map(|(place, constraint)| {
            let kind = match constraint {
                Component::Class(names) => names.iter().next().unwrap().as_str(),
                Component::MinLength(_) => "length",
                _ => "pattern",
            };
            let message = shape.messages_of(place)[0].lexical();
            (kind, shape.severity_of(place).clone(), message)
        })
        .collect();
    stated.sort_unstable_by_key(|(kind, ..)| *kind);
    assert_eq!(
        stated,
        [
            ("http://example.org/A", Severity::Warning, "all"),
            ("http://example.org/B", Severity::Warning, "no B"),
            ("length", Severity::Info, "all"),
            ("pattern", Severity::Violation, "no a"),
        ]
    );
}

#[test]
fn a_constraint_can_be_deactivated() {
    let shape = only(
        ":S sh:minLength 1 {| sh:deactivated true |} ; sh:maxLength 2 {| sh:deactivated false |} ;
           sh:pattern \"a\" ; sh:flags \"i\" {| sh:deactivated true |} ;
           sh:class :A {| sh:deactivated true |}, :B .",
    );
    let names: Vec<_> = shape
        .constraints()
        .iter()
        .map(|c| format!("{c:?}"))
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names[0].contains("/B") && names[1].starts_with("MaxLength"));
    let shapes = read(
        ":S sh:closed true ; sh:property :P {| sh:deactivated true |} . :P sh:path :p ; sh:minCount 1 .",
    );
    let shape = shapes.iter().next().unwrap();
    assert!(shape.properties().is_empty());
    let Component::Closed {
        ignored_properties, ..
    } = &shape.constraints()[0]
    else {
        panic!("{shape:?}");
    };
    // The property is still one of the shape.
    assert_eq!(ignored_properties.len(), 1);
}

#[test]
fn what_is_said_about_a_constraint_has_to_be_well_formed() {
    for (statement, reason) in [
        ("sh:severity sh:Info, sh:Warning", IllFormed::SeveralValues),
        ("sh:severity \"Info\"", IllFormed::NoIri),
        ("sh:message :a", IllFormed::NotA("text")),
        ("sh:deactivated true, false", IllFormed::SeveralValues),
        ("sh:deactivated 1", IllFormed::NotA("xsd:boolean")),
        ("sh:deactivated :a", IllFormed::NotA("xsd:boolean")),
    ] {
        let shape = format!(":S sh:minLength 1 {{| {statement} |}} .");
        assert_eq!(
            error(&shape).problem(),
            &ShapeProblem::IllFormed(reason),
            "{shape}"
        );
    }
}

#[cfg(not(feature = "engine"))]
#[test]
fn only_the_engine_has_constraints_that_are_queries() {
    for shape in [
        ":S sh:targetNode :a ; sh:property [ sh:path :p ; sh:sparql [] ] .",
        ":C a sh:ConstraintComponent . :S sh:targetNode :a .",
    ] {
        assert_eq!(
            error(shape).problem(),
            &ShapeProblem::Unsupported,
            "{shape}"
        );
    }
}
#[test]
fn what_is_not_supported_is_refused() {
    for shape in [
        ":S sh:targetNode :a ; sh:expression [] .",
        ":S sh:targetNode [ sh:nodes :a ] .",
        #[cfg(not(feature = "engine"))]
        ":S sh:targetNode :a ; sh:deactivated [] .",
        #[cfg(not(feature = "engine"))]
        ":S sh:targetNode :a ; sh:parameter [ sh:path :p ] .",
        ":G sh:entailment <http://www.w3.org/ns/entailment/OWL-Direct> .",
        ":S sh:targetClass :A {| sh:deactivated true |} ; sh:minLength 1 .",
        ":S sh:condition :A {| sh:deactivated true |} ; sh:minLength 1 .",
    ] {
        assert_eq!(
            error(shape).problem(),
            &ShapeProblem::Unsupported,
            "{shape}"
        );
    }
}

#[test]
fn what_is_not_well_formed_is_refused() {
    for (shape, reason) in [
        (
            ":S sh:path :p ; sh:minCount 1, 2 .",
            IllFormed::SeveralValues,
        ),
        (
            ":S sh:path :p ; sh:minCount 1.0 .",
            IllFormed::NotA("xsd:integer"),
        ),
        (":S sh:minCount 1 .", IllFormed::OnlyForProperties),
        (":S sh:targetClass \"A\" .", IllFormed::NoIri),
        (":S sh:class ( :A \"B\" ) .", IllFormed::NoIri),
        (":S sh:minInclusive :a .", IllFormed::NoLiteral),
        (":S sh:in :a .", IllFormed::NoList),
        (
            ":S sh:in _:l . _:l rdf:first 1 ; rdf:rest _:l .",
            IllFormed::NoList,
        ),
        (
            ":S sh:in _:l . _:l rdf:first 1, 2 ; rdf:rest () .",
            IllFormed::NoList,
        ),
        (":S sh:nodeKind :IRI .", IllFormed::NoNodeKind),
        (":S sh:uniqueLang true .", IllFormed::OnlyForProperties),
        (":S sh:reifierShape :T .", IllFormed::OnlyForProperties),
        (
            ":S sh:path ( :p :q ) ; sh:reifierShape :T .",
            IllFormed::LongPath,
        ),
        (
            ":S sh:path :p ; sh:reificationRequired true .",
            IllFormed::RequiredAlone,
        ),
        (":S sh:lessThan :p .", IllFormed::OnlyForProperties),
        (
            ":S sh:qualifiedValueShape [] ; sh:qualifiedMinCount 1 .",
            IllFormed::OnlyForProperties,
        ),
        (":S sh:or :T .", IllFormed::NoList),
        (":S sh:closed 1 .", IllFormed::NotA("xsd:boolean")),
        (
            ":S sh:languageIn ( \"no tag\" ) .",
            IllFormed::NotA("language tag"),
        ),
        (
            ":S sh:nodeKind ( sh:IRIOrLiteral ) .",
            IllFormed::NoNodeKind,
        ),
        (":S a sh:PropertyShape .", IllFormed::Missing),
        (
            ":S a sh:NodeShape ; sh:path :p .",
            IllFormed::PathOfNodeShape,
        ),
        (
            ":S sh:property :T . :T :p :a .",
            IllFormed::OnlyForProperties,
        ),
        (":S sh:property \"T\" .", IllFormed::NoShape),
        (
            "[] a sh:NodeShape, rdfs:Class .",
            IllFormed::ClassWithoutIri,
        ),
        (
            ":S sh:path :p ; sh:minCout 1 ; sh:minLength 1 .",
            IllFormed::UnknownTerm,
        ),
        (":S sh:flags \"i\" .", IllFormed::FlagsAlone),
        (":S sh:pattern 1 .", IllFormed::NotA("xsd:string")),
        (
            ":S sh:minLength 1 ; sh:deactivated \"yes\" .",
            IllFormed::NotA("xsd:boolean"),
        ),
        (
            ":S sh:minLength 1 ; sh:message 1 .",
            IllFormed::NotA("text"),
        ),
        (
            ":S sh:minLength 1 ; sh:severity \"high\" .",
            IllFormed::NoIri,
        ),
    ] {
        assert_eq!(
            error(shape).problem(),
            &ShapeProblem::IllFormed(reason),
            "{shape}"
        );
    }
}

#[test]
fn a_shape_that_leads_to_itself_is_refused() {
    let found = error(":S sh:path :p ; sh:property :T . :T sh:path :q ; sh:property :S .");
    assert_eq!(found.problem(), &ShapeProblem::Recursive);
    // Two ways to one shape are no circle.
    read(":S sh:property :T, :U . :T sh:path :p ; sh:property :U . :U sh:path :q .");
    let deep: String = (0..20_000)
        .map(|n| format!(":S{n} sh:path :p ; sh:property :S{} .\n", n + 1))
        .collect();
    read(&format!("{deep} :S20000 sh:path :p ."));
}

#[test]
fn conditions_count_for_what_leads_to_itself_and_have_a_depth() {
    for shape in [
        ":S sh:condition [ sh:node :S ] .",
        ":S sh:targetWhere :S .",
        ":S sh:property :T . :T sh:path :p ; sh:condition [ sh:targetWhere :S ] .",
    ] {
        assert_eq!(error(shape).problem(), &ShapeProblem::Recursive, "{shape}");
    }
    let nested = |count: usize| {
        let shapes = (0..count).map(|n| match n % 2 {
            0 => format!(":S{n} sh:targetWhere :S{} .", n + 1),
            _ => format!(":S{n} sh:node [ sh:condition :S{} ] .", n + 1),
        });
        shapes.collect::<String>() + &format!(":S{count} sh:minLength 1 .")
    };
    read(&nested(64));
    assert_eq!(error(&nested(65)).problem(), &ShapeProblem::TooLarge);
    assert_eq!(error(&nested(5_000)).problem(), &ShapeProblem::TooLarge);
}

#[test]
fn messages_name_the_shape_and_the_property() {
    let shown = |turtle: &str| error(turtle).to_string();
    assert_eq!(
        shown(":S sh:targetNode :a ; sh:expression :T ."),
        "shape <http://example.org/S>: sh:expression is not supported yet"
    );
    assert_eq!(
        shown(":S sh:targetNode :a ; sh:property [ sh:path :p ; sh:nodeByExpression :T ] ."),
        "a shape for the property <http://example.org/p>: sh:nodeByExpression is not supported yet"
    );
    assert_eq!(
        shown(":S sh:property [ sh:path :p ; sh:pattern \"(a\" ] ."),
        "a shape for the property <http://example.org/p>: sh:pattern: a group is not closed (character 3)"
    );
    assert_eq!(
        shown(":S sh:minCout 1 ; sh:minLength 1 ."),
        "shape <http://example.org/S>: sh:minCout is no term of SHACL"
    );
}

#[test]
fn shapes_can_be_in_shapes() {
    // Each refers to :T, which is one shape.
    for shape in [
        ":S sh:node :T .",
        ":S sh:not :T .",
        ":S sh:and ( :T ) .",
        ":S sh:or ( :T [ sh:nodeKind sh:IRI ] ) .",
        ":S sh:xone ( :T ) .",
        ":S sh:property [ sh:path :p ; sh:qualifiedValueShape :T ; sh:qualifiedMaxCount 1 ] .",
    ] {
        let shapes = read(&format!("{shape} :T sh:nodeKind sh:IRI ."));
        let named = shapes
            .iter()
            .filter(|shape| shape.id() == &iri("http://example.org/T"));
        assert_eq!(named.count(), 1, "{shape}");
    }
    // One that is switched off is there no more, and what refers to it holds.
    let shapes = read(":S sh:node :T . :T sh:deactivated true ; sh:nodeKind sh:IRI .");
    assert!(
        shapes
            .iter()
            .all(|shape| shape.id() != &iri("http://example.org/T"))
    );
}

#[test]
fn a_shape_can_refer_to_itself_in_no_way() {
    for shape in [
        ":S sh:node :S .",
        ":S sh:not [ sh:or ( [ sh:nodeKind sh:IRI ] :S ) ] .",
        ":S sh:property [ sh:path :p ; sh:qualifiedValueShape :S ; sh:qualifiedMinCount 1 ] .",
    ] {
        let found = error(shape).to_string();
        assert!(found.contains("leads back to the shape itself"), "{found}");
    }
}

#[test]
fn a_shapes_graph_says_what_has_to_be_inferred() {
    let shapes = read(
        ":G sh:entailment <http://www.w3.org/ns/owl-profile/RL> ,
            <http://www.w3.org/ns/entailment/RDFS> .
         :H sh:entailment <http://www.w3.org/ns/entailment/RDFS> , sh:RulesEntailment .",
    );
    let expected = [Entailment::Rdfs, Entailment::Owl2Rl, Entailment::Rules];
    assert_eq!(shapes.entailments(), expected);
}

#[test]
fn counts_have_no_size_limit() {
    let parse = |text| Count::parse(text).unwrap();
    assert!(parse(" +2 ").is_reached_by(2) && !parse("2").is_reached_by(1));
    assert!(parse("2").is_exceeded_by(3) && !parse("2").is_exceeded_by(2));
    assert!(parse("-1").is_exceeded_by(0) && parse("-1").is_reached_by(0));
    assert!(!parse("99999999999999999999").is_reached_by(5));
    assert!(parse("-99999999999999999999").is_reached_by(0));
    for wrong in ["", "+", "1.0", "1e3", "--1", "٣"] {
        assert_eq!(Count::parse(wrong), None, "{wrong}");
    }
}

#[test]
fn values_are_tested_as_sparql_compares_them() {
    // The constraint, the values that conform, and those that do not.
    for (constraint, right, wrong) in [
        (
            "sh:datatype xsd:integer",
            "1, -5",
            "\"a\"^^xsd:integer, 1.0, \"1\", :a, \"300\"^^xsd:byte",
        ),
        (
            "sh:datatype ( xsd:string rdf:langString )",
            "\"a\", \"a\"@en",
            "1",
        ),
        ("sh:datatype :own", "\"any\"^^:own", "\"any\""),
        ("sh:nodeKind sh:IRI", ":a", "1, _:b"),
        ("sh:nodeKind sh:BlankNodeOrLiteral", "1, _:b", ":a"),
        ("sh:nodeKind ( sh:IRI sh:BlankNode )", ":a, _:b", "1"),
        (
            "sh:minExclusive 1",
            "1.5, 2, 1.1e0",
            "1, 1.0, 0, \"2\", :a, _:b",
        ),
        (
            "sh:minInclusive 1",
            "1, 1.0, 1e0",
            "0.99, \"NaN\"^^xsd:double",
        ),
        (
            "sh:maxExclusive 1",
            "0, \"-INF\"^^xsd:float",
            "1, 2, \"a\"^^xsd:integer",
        ),
        (
            "sh:maxInclusive \"b\"",
            "\"a\", \"b\"",
            "\"c\", \"a\"@en, 1",
        ),
        ("sh:maxInclusive 0.1", "\"0.1\"^^xsd:float", "0.2"),
        (
            "sh:minInclusive \"2024-01-01\"^^xsd:date",
            "\"2024-02-29\"^^xsd:date",
            "\"2023-12-31\"^^xsd:date, \"2024-02-30\"^^xsd:date, \"2024-06-01T00:00:00\"^^xsd:dateTime",
        ),
        (
            "sh:minInclusive \"2002-10-10T12:00:00-05:00\"^^xsd:dateTime",
            "\"2002-10-10T12:00:00-05:00\"^^xsd:dateTime",
            "\"2002-10-10T12:00:00\"^^xsd:dateTime, \"2002-10-09T12:00:00-05:00\"^^xsd:dateTime",
        ),
        (
            "sh:maxExclusive \"P1D\"^^xsd:duration",
            "\"PT23H\"^^xsd:duration",
            "\"P1M\"^^xsd:duration",
        ),
        ("sh:minInclusive true", "true", "false"),
        ("sh:minInclusive \"a\"@en", "", "\"b\"@en"),
        (
            "sh:minLength 2",
            "\"ab\", \"é€\", 10, :a",
            "\"a\", \"é\", _:b",
        ),
        ("sh:maxLength 2", "\"ab\", \"é€\"", "\"abc\", _:b"),
        (
            "sh:pattern \"^b\" ; sh:flags \"i\"",
            "\"Bc\"",
            "\"ab\", _:b",
        ),
        ("sh:pattern \"example\"", ":a", "\"a\""),
    ] {
        let shape = only(&format!(":S {constraint} ."));
        let test = ValueTest::of(&shape.constraints()[0]).unwrap();
        for (values, expected) in [(right, true), (wrong, false)] {
            if values.is_empty() {
                continue;
            }
            let values = graph(&format!(":s :p {values} ."));
            for (_, value) in values.about(&iri("http://example.org/s")) {
                assert_eq!(
                    test.accepts(&value.borrowed()),
                    expected,
                    "{constraint}: {value:?}"
                );
            }
        }
    }
    for other in [
        "sh:class :A",
        "sh:in ( 1 )",
        "sh:hasValue 1",
        "sh:path :p ; sh:minCount 1",
    ] {
        assert!(ValueTest::of(&only(&format!(":S {other} .")).constraints()[0]).is_none());
    }
}
