//! Shapes that say what others are for, and nodes that are compared with each other.
use super::{check, shapes_of, triples, validate};
use crate::engine::Settings;
use std::fmt::Write as _;

const DATA: &str = ":a a :Person ; :age 40 ; :job :j . :b a :Person ; :age 10 . :c :age 50 .
    :d a :Person ; :job :j . :j :age 60 .";

#[tokio::test]
async fn what_conforms_to_a_shape_can_be_a_target() {
    let adult = "[ sh:property [ sh:path :age ; sh:minCount 1 ; sh:minInclusive 18 ] ]";
    for (target, expected) in [
        (adult, vec!["<a>", "<c>", "<j>"]),
        (
            "[ sh:class :Person ; sh:property [ sh:path :job ; sh:maxCount 0 ] ]",
            vec!["<b>"],
        ),
        ("[ sh:path :job ; sh:hasValue :j ]", vec!["<a>", "<d>"]),
        (
            "[ sh:path [ sh:inversePath :job ] ; sh:minCount 2 ]",
            vec!["<j>"],
        ),
        ("[ sh:in ( :j :elsewhere :job ) ]", vec!["<j>"]),
        // Without a violation or a warning, every node conforms.
        (
            "[ sh:class :Person ; sh:severity sh:Info ; sh:in ( :b ) {| sh:severity sh:Violation |} ]",
            vec!["<b>"],
        ),
        // The condition does not hold for the others, and so nothing is wrong with them.
        (
            "[ sh:condition [ sh:class :Person ] ; sh:nodeKind sh:Literal ; sh:deactivated false ] , [ sh:class :Nothing ]",
            vec![
                "\"10\"", "\"40\"", "\"50\"", "\"60\"", "<Person>", "<c>", "<j>",
            ],
        ),
    ] {
        let shape = format!(":S sh:targetWhere {target} ; sh:path :q ; sh:minCount 1 .");
        let found = check(&shape, DATA).await.into_iter();
        let found =
            found.map(|node| node.replace("^^<http://www.w3.org/2001/XMLSchema#integer>", ""));
        assert_eq!(found.collect::<Vec<_>>(), expected, "{target}");
    }
}

#[tokio::test]
async fn every_node_conforms_to_a_deactivated_shape() {
    let shape = ":S sh:targetWhere [ sh:deactivated true ] ; sh:nodeKind sh:Literal .";
    assert_eq!(check(shape, ":a :p :b , 1 .").await, ["<a> <a>", "<b> <b>"]);
}

#[tokio::test]
async fn a_shape_is_only_for_nodes_that_meet_its_conditions() {
    let adult = ":Adult sh:property [ sh:path :age ; sh:minCount 1 ; sh:minInclusive 18 ] .";
    let own = ":S sh:targetClass :Person ; sh:condition :Adult ; sh:path :q ; sh:minCount 1 .";
    assert_eq!(check(&[own, adult].concat(), DATA).await, ["<a>"]);
    // It is about the focus node, and not about the values.
    let property =
        ":S sh:targetClass :Person ; sh:property [ sh:path :job ; sh:nodeKind sh:Literal ;
        sh:condition :Adult ] .";
    assert_eq!(check(&[property, adult].concat(), DATA).await, ["<a> <j>"]);
    // Whoever asks gets the answer that nothing is wrong.
    let nested =
        ":S sh:targetClass :Person ; sh:not [ sh:condition :Adult ; sh:nodeKind sh:Literal ] .";
    assert_eq!(
        check(&[nested, adult].concat(), DATA).await,
        ["<b> <b>", "<d> <d>"]
    );
    let closed = ":S sh:targetNode :a ; sh:closed true ; sh:property [ sh:path :age ;
        sh:condition [ sh:nodeKind sh:Literal ] ; sh:minCount 5 ] , [ sh:path :job ] .";
    assert_eq!(check(closed, DATA).await, ["<a> <Person>"]);
    let two = ":S sh:targetClass :Person ; sh:condition :Adult , [ sh:in ( :b :d ) ] ; sh:nodeKind sh:Literal .";
    assert!(check(&[two, adult].concat(), DATA).await.is_empty());
}

#[tokio::test]
async fn conditions_can_have_conditions() {
    // As many as there can be.
    let mut shapes = ":S0 sh:targetNode :a ; sh:nodeKind sh:Literal .".to_owned();
    for number in 0..64 {
        writeln!(shapes, ":S{number} sh:condition :S{} .", number + 1).unwrap();
    }
    // The innermost one does not hold, so the one before is ignored and holds, and so on.
    shapes.push_str(":S64 sh:nodeKind sh:Literal .");
    assert_eq!(check(&shapes, ":a :p 1 .").await, ["<a> <a>"]);
}

#[tokio::test]
async fn a_condition_that_is_a_class_stands_for_those_above_it() {
    let shape = ":S sh:targetNode :a, :b ; sh:condition :Sub ; sh:nodeKind sh:Literal .
        :Sub a sh:NodeShape, rdfs:Class ; rdfs:subClassOf :Mid . :Mid rdfs:subClassOf :Top .
        :Top a sh:NodeShape, rdfs:Class ; sh:property [ sh:path :p ; sh:minCount 1 ] .";
    assert_eq!(check(shape, ":a :p 1 . :b :q 1 .").await, ["<a> <a>"]);
}

#[tokio::test]
async fn target_nodes_are_told_apart_by_their_values() {
    let data = ":a a :C ; :p 1 , 2 ; :q 1 . :b a :C ; :p 2 , 1 . :c a :C ; :p 1 ; :q 2 . :d a :C .
        :e a :C ; :q 1 , 2 . :f a :C ; :p 01 , 2 . :g :p 1 , 2 ; :q 1 . :h a :C ; :s :g , :d , :b .";
    for (constraint, expected) in [
        ("sh:uniqueValuesFor :p", vec!["<a>", "<b>"]),
        ("sh:uniqueValuesFor ( :p )", vec!["<a>", "<b>"]),
        ("sh:uniqueValuesFor ( :p :q )", vec![]),
        ("sh:uniqueValuesFor ( :q :none )", vec![]),
        ("sh:uniqueValuesFor ()", vec![]),
        // The values are compared with the target nodes, though these are others.
        ("sh:path :s ; sh:uniqueValuesFor :p", vec!["<h>"]),
    ] {
        let shape = format!(":S sh:targetClass :C ; {constraint} .");
        assert_eq!(check(&shape, data).await, expected, "{constraint}");
    }
    // The targets are those of the shape, whoever asks.
    let shape = ":S sh:targetNode :g ; sh:node :T . :T sh:targetClass :C ; sh:uniqueValuesFor :p .";
    assert_eq!(check(shape, data).await, ["<g> <g>", "<a>", "<b>"]);
    let shapes = shapes_of(
        ":S sh:targetNode :h ; sh:path :s ; sh:uniqueValuesFor :p .
        :S sh:targetNode :a , :b .",
    );
    let found = validate(Settings::default(), &[(None, &triples(data))], &shapes).await;
    // Both :g and :b have the values of :a.
    assert_eq!(found.into_values().collect::<Vec<_>>(), [2]);
}

#[tokio::test]
async fn many_nodes_are_compared() {
    const COUNT: usize = 9_000;
    let mut data = String::new();
    for node in 0..COUNT {
        // The first third has the same value.
        let value = if node < COUNT / 3 { 0 } else { node };
        writeln!(data, ":n{node} a :C ; :p {value} ; :q {value} .").unwrap();
    }
    let shape = ":S sh:targetClass :C ; sh:uniqueValuesFor ( :p :q ) .";
    assert_eq!(check(shape, &data).await.len(), COUNT / 3);
}
