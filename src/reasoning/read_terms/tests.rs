//! Which rules can tell two spellings of a value from one.
use crate::reasoning::{RuleBlock, RuleSelection};
use std::collections::BTreeSet;

const SPACES: [(&str, &str); 3] = [
    ("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "rdf:"),
    ("http://www.w3.org/2000/01/rdf-schema#", "rdfs:"),
    ("http://www.w3.org/2002/07/owl#", "owl:"),
];
fn names(selection: impl IntoIterator<Item = RuleBlock>) -> BTreeSet<Vec<String>> {
    let selection: RuleSelection = selection.into_iter().collect();
    let short = |iri: &str| {
        let mut spaces = SPACES.iter();
        let short =
            spaces.find_map(|(space, name)| Some(format!("{name}{}", iri.strip_prefix(space)?)));
        short.unwrap()
    };
    let rules = selection.value_rules();
    rules
        .map(|rule| {
            let names: BTreeSet<_> = rule.iter().map(|iri| short(iri.as_str())).collect();
            names.into_iter().collect()
        })
        .collect()
}

#[test]
fn only_some_rules_can_tell_two_spellings_apart() {
    let rules = names([
        RuleBlock::RdfsCore,
        RuleBlock::OwlRelational,
        RuleBlock::OwlEquality,
        RuleBlock::OwlConsistency,
        RuleBlock::OwlLists,
    ]);
    let has =
        |names: &[&str]| rules.contains(&names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>());
    // Two facts with the value, or one and the object of `owl:hasValue`.
    assert!(
        has(&["owl:InverseFunctionalProperty", "rdf:type"]),
        "{rules:?}"
    );
    assert!(has(&["owl:hasValue", "owl:onProperty"]));
    assert!(has(&["owl:propertyDisjointWith"]));
    assert!(has(&["owl:disjointWith", "rdf:type"]));
    assert!(has(&["owl:sameAs"]));
    assert!(
        rules
            .iter()
            .any(|names| names.contains(&"owl:hasKey".to_owned()))
    );
    // The fact that follows can repeat one with another spelling.
    assert!(has(&["rdfs:subPropertyOf"]));
    // A value is met only once.
    assert!(!has(&["rdfs:domain"]) && !has(&["rdfs:range"]));
    assert!(!has(&["rdf:type", "rdfs:subClassOf"]));
    // With such a rule every input would have its values compared.
    let everywhere = |names: &Vec<String>| names.iter().all(|name| name == "rdf:type");
    assert!(!rules.iter().any(everywhere), "{rules:?}");
}
