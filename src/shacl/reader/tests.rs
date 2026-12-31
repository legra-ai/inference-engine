//! Shapes that the reader has to know.
use super::Reader;
use crate::shacl::{
    ShapeProblem,
    tests::{graph, iri},
};

/// Without the error, every node would conform to the shape that is missing.
#[test]
fn a_shape_that_was_not_read_is_an_error() {
    for (property, statements) in [
        ("condition", ":S sh:condition :M ."),
        ("targetWhere", ":S sh:targetWhere :M ."),
        ("property", ":S sh:property :M . :M sh:path :p ."),
        ("node", ":S sh:node :M ."),
        ("not", ":S sh:not :M ."),
        ("and", ":S sh:and ( :M ) ."),
        ("or", ":S sh:or ( :M ) ."),
        ("xone", ":S sh:xone ( :M ) ."),
        ("someValue", ":S sh:path :p ; sh:someValue :M ."),
        ("memberShape", ":S sh:memberShape :M ."),
        ("reifierShape", ":S sh:path :p ; sh:reifierShape :M ."),
        (
            "qualifiedValueShape",
            ":S sh:path :p ; sh:qualifiedValueShape :M ; sh:qualifiedMinCount 1 .",
        ),
        (
            "qualifiedValueShape",
            ":S sh:path :p ; sh:qualifiedValueShape :S2 ; sh:qualifiedMinCount 1 ;
                sh:qualifiedValueShapesDisjoint true .
             :Parent sh:property :S , [ sh:path :p ; sh:qualifiedValueShape :M ] .",
        ),
    ] {
        let graph = graph(&format!(
            "{statements} :M sh:nodeKind sh:IRI . :S2 sh:class :C ."
        ));
        let missing = iri("http://example.org/M");
        let read = |has_all: bool| {
            let reader = Reader::of(&graph, |kinds| {
                let mut shapes = kinds.shapes(&graph);
                shapes.retain(|shape| has_all || **shape != missing);
                shapes
            });
            reader.unwrap().read()
        };
        let error = read(false).expect_err(statements);
        assert_eq!(error.problem(), &ShapeProblem::NotRead, "{statements}");
        assert!(
            error.property().as_str().ends_with(&format!("#{property}")),
            "{error}"
        );
        read(true).expect(statements);
    }
}
