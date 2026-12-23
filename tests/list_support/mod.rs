//! Random graphs with lists, and the plain rules for the lengths of these lists.
#![allow(dead_code, reason = "each test uses some of this")]
use super::owl_support::{Graph, Numbers, ontology};
use datalog_structural_model::Program;
use inference_engine::reasoning::RuleSelection;
use std::num::NonZeroUsize;

/// The most members that a random list has.
pub const LONGEST: usize = 3;

/// The cells of a list. The first one is `name`, unless there are no members.
pub fn list(graph: &mut Graph, name: &str, members: &[String]) -> String {
    let cell = |i: usize| match i {
        _ if i == members.len() => "rdf:nil".to_owned(),
        0 => name.to_owned(),
        i => format!("{name}-{i}"),
    };
    for (i, member) in members.iter().enumerate() {
        graph.add(&cell(i), "rdf:first", member);
        graph.add(&cell(i), "rdf:rest", &cell(i + 1));
    }
    cell(0)
}
/// An ontology with chains, intersections, unions and enumerations. Some of these lists
/// come from another property, or an equal term if `equal` is set.
pub fn with_lists(seed: u64, statements: usize, equal: bool) -> Graph {
    let mut graph = ontology(seed, statements);
    let mut numbers = Numbers(seed ^ 0x5151);
    for number in 0..3 + numbers.below(4) {
        let (property, kind, member) = [
            ("owl:propertyChainAxiom", "p", "p"),
            ("owl:intersectionOf", "c", "c"),
            ("owl:intersectionOf", "c", "r"),
            ("owl:unionOf", "c", "c"),
            ("owl:oneOf", "c", "x"),
            ("owl:hasKey", "c", "p"),
        ][numbers.below(if equal { 6 } else { 5 }) as usize];
        let length = numbers.below(LONGEST as u64 + 1);
        let names = |numbers: &mut Numbers, kind| format!("urn:{kind}{}", numbers.below(4));
        let members: Vec<_> = (0..length).map(|_| names(&mut numbers, member)).collect();
        let subject = names(&mut numbers, kind);
        let head = list(&mut graph, &format!("urn:l{number}"), &members);
        match numbers.below(6) {
            // The rules find out that this is an axiom.
            0 => {
                graph.add("urn:has", "rdfs:subPropertyOf", property);
                graph.add(&subject, "urn:has", &head);
            }
            1 if equal && length > 0 => {
                let other = format!("urn:other{number}");
                graph.add(&subject, property, &other);
                graph.add(&other, "owl:sameAs", &head);
            }
            2 if equal && length > 0 => {
                graph.add(&subject, property, &head);
                graph.add(&members[0], "owl:sameAs", &names(&mut numbers, member));
            }
            _ => graph.add(&subject, property, &head),
        }
    }
    if equal {
        let kinds = ["owl:maxCardinality", "owl:maxQualifiedCardinality"];
        graph.add("urn:c1", kinds[numbers.below(2) as usize], "urn:one");
        graph.add("urn:c1", "owl:onProperty", "urn:p1");
        graph.add(
            "urn:c1",
            "owl:onClass",
            ["owl:Thing", "urn:c2"][numbers.below(2) as usize],
        );
    }
    graph
}
/// The rules of a selection as the recommendation has them, for each length.
pub fn program(selection: &RuleSelection) -> Program {
    let flat = selection.rules().map(|rule| rule.definition());
    let lists = selection.list_rules().flat_map(|rule| {
        let lengths = (1..=LONGEST).filter_map(NonZeroUsize::new);
        lengths.flat_map(move |length| rule.rules(length).unwrap())
    });
    let singles = selection.cardinality_rules().map(|rule| rule.definition());
    Program {
        rules: flat.chain(lists).chain(singles).collect(),
    }
}
