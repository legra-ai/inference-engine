use super::*;
use std::collections::BTreeSet;

/// The terms of OWL 2 that no rule set reads, although they mean something.
const UNREAD: [&str; 17] = [
    "ReflexiveProperty",
    "bottomDataProperty",
    "bottomObjectProperty",
    "cardinality",
    "datatypeComplementOf",
    "disjointUnionOf",
    "hasSelf",
    "imports",
    "minCardinality",
    "minQualifiedCardinality",
    "onDataRange",
    "onDatatype",
    "onProperties",
    "qualifiedCardinality",
    "rational",
    "real",
    "withRestrictions",
];
/// Every term of the OWL 2 namespace document, and those of the structural specification.
const OWL: &str = "AllDifferent AllDisjointClasses AllDisjointProperties Annotation \
    AnnotationProperty AsymmetricProperty Axiom Class DataRange DatatypeProperty \
    DeprecatedClass DeprecatedProperty FunctionalProperty InverseFunctionalProperty \
    IrreflexiveProperty NamedIndividual NegativePropertyAssertion Nothing ObjectProperty \
    Ontology OntologyProperty ReflexiveProperty Restriction SymmetricProperty Thing \
    TransitiveProperty allValuesFrom annotatedProperty annotatedSource annotatedTarget \
    assertionProperty backwardCompatibleWith bottomDataProperty bottomObjectProperty \
    cardinality complementOf datatypeComplementOf deprecated differentFrom disjointUnionOf \
    disjointWith distinctMembers equivalentClass equivalentProperty hasKey hasSelf hasValue \
    imports incompatibleWith intersectionOf inverseOf maxCardinality maxQualifiedCardinality \
    members minCardinality minQualifiedCardinality onClass onDataRange onDatatype onProperties \
    onProperty oneOf priorVersion propertyChainAxiom propertyDisjointWith qualifiedCardinality \
    rational real sameAs someValuesFrom sourceIndividual targetIndividual targetValue \
    topDataProperty topObjectProperty unionOf versionIRI versionInfo withRestrictions";

fn term(local: &str) -> String {
    format!("{}{local}>", OwlReading::NAMESPACE)
}
fn reading(blocks: &[RuleBlock]) -> OwlReading {
    let selection = blocks.iter().copied().collect();
    OwlReading::new(&selection, std::iter::empty())
}

#[test]
fn every_term_of_owl_is_read_or_without_logic_or_reported() {
    let all = OwlReading::new(&RuleSelection::owl2_rl(), std::iter::empty());
    let mut reported = BTreeSet::new();
    for local in OWL.split_whitespace() {
        let read = all.read.contains(&term(local));
        match all.doubt(&term(local)) {
            Some(Doubt::None) => {
                assert!(!read, "{local}");
                reported.insert(local);
            }
            Some(Doubt::Value) => assert!(read && OwlReading::MAXIMA.contains(&local)),
            None => assert!(
                read || OwlReading::WITHOUT_LOGIC.contains(&local),
                "{local}"
            ),
        }
    }
    assert_eq!(reported, BTreeSet::from(UNREAD));
    let known: BTreeSet<_> = OWL.split_whitespace().collect();
    assert!(OwlReading::WITHOUT_LOGIC.iter().all(|t| known.contains(t)));
    for read in &all.read {
        assert!(
            OwlReading::local(read).is_none_or(|local| known.contains(local)),
            "{read}"
        );
    }
}
#[test]
fn a_term_outside_owl_is_not_looked_at_and_a_misspelled_one_is_reported() {
    let rdfs = reading(&[RuleBlock::RdfsCore]);
    assert_eq!(
        rdfs.doubt("<http://www.w3.org/2000/01/rdf-schema#label>"),
        None
    );
    assert_eq!(rdfs.doubt("\"owl:hasSelf\""), None);
    assert_eq!(rdfs.doubt(&term("transitiveProperty")), Some(Doubt::None));
}
#[test]
fn a_term_that_a_rule_file_names_is_read() {
    let iri = "http://www.w3.org/2002/07/owl#hasSelf";
    let files = OwlReading::new(&RuleSelection::default(), std::iter::once(iri));
    assert_eq!(files.doubt(&term("hasSelf")), None);
    assert_eq!(files.doubt(&term("minCardinality")), Some(Doubt::None));
}
#[test]
fn the_message_names_the_rule_set_that_reads_the_term() {
    let message =
        |local, value, statements| UnusedTerm::new(&term(local), value, statements).message();
    assert_eq!(
        message("TransitiveProperty", false, 2),
        "2 statements with owl:TransitiveProperty are not used by the selected rules. The \
         rule set owl-relational reads this term."
    );
    assert!(message("unionOf", false, 1).contains("rule set owl-lists reads"));
    assert!(message("hasSelf", false, 1).starts_with("1 statement with owl:hasSelf is not"));
    assert!(message("maxCardinality", true, 1).contains("has a value other than 0 and 1"));
    assert!(message("imports", false, 1).contains("imported documents are not loaded"));
}
#[test]
fn a_maximum_of_zero_or_one_has_many_spellings() {
    let number = "^^<http://www.w3.org/2001/XMLSchema#nonNegativeInteger>";
    for value in ["0", "1", "00", "+1", "1.0", "0.000", "01"] {
        assert!(
            OwlReading::is_zero_or_one(&format!("\"{value}\"{number}")),
            "{value}"
        );
    }
    for value in ["2", "10", "1.5", "-1", "", ".", "x", "100"] {
        assert!(
            !OwlReading::is_zero_or_one(&format!("\"{value}\"{number}")),
            "{value}"
        );
    }
    for other in ["<urn:1>", "\"1\"", "\"1\"@en"] {
        assert!(!OwlReading::is_zero_or_one(other), "{other}");
    }
}
#[test]
fn the_summary_lists_the_terms_with_the_most_statements() {
    let mut all = UnusedOwl::default();
    assert_eq!(all.to_string(), "");
    all.add(UnusedTerm::new(&term("hasSelf"), false, 1));
    assert_eq!(
        all.to_string(),
        "1 OWL statement is not used by the selected rules\n  1 with owl:hasSelf\n"
    );
    for n in 2..=12 {
        all.add(UnusedTerm::new(&term(&format!("x{n}")), false, n));
    }
    let text = all.to_string();
    assert!(
        text.starts_with(
            "78 OWL statements are not used by the selected rules\n  12 with owl:x12\n"
        )
    );
    assert!(text.ends_with("  3 with owl:x3\n  and others, with 2 more terms\n"));
}
