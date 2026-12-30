//! What the procedures for RDF and RDFS say for sure, and what they leave open.
//!
//! `rdfs_conformance.rs` asks them about the W3C tests.
#[allow(dead_code, reason = "this uses some of the procedures")]
#[path = "rdfs_conformance_support/graph.rs"]
mod graph;
#[allow(dead_code, reason = "this uses some of the procedures")]
#[path = "rdfs_conformance_support/procedures.rs"]
mod procedures;
use inference_engine::reasoning::LiteralRuleSelection;
use oxrdf::{NamedNode, Triple};
use procedures::{Decision, Target, check, decide, rdf_decide};

fn triple(s: &str, p: &str, o: &str) -> Triple {
    Triple::new(
        NamedNode::new(s).unwrap(),
        NamedNode::new(p).unwrap(),
        NamedNode::new(o).unwrap(),
    )
}
#[tokio::test]
async fn the_rdf_canonical_model_refutes_an_unmatched_target() {
    let source = vec![triple("urn:source:a", "urn:source:p", "urn:source:b")];
    let target = vec![triple("urn:source:other", "urn:source:p", "urn:source:b")];
    assert!(matches!(
        rdf_decide(
            source,
            Target::Graph(target),
            LiteralRuleSelection::default()
        )
        .await
        .unwrap(),
        Decision::Proved(false)
    ));
}
#[tokio::test]
async fn an_rdfs_positive_proof_is_refuted_under_rdf_semantics() {
    let source = vec![
        triple(
            "urn:source:a",
            "http://www.w3.org/1999/02/22-rdf-syntax-ns#type",
            "urn:source:C",
        ),
        triple(
            "urn:source:C",
            "http://www.w3.org/2000/01/rdf-schema#subClassOf",
            "urn:source:D",
        ),
    ];
    let target = vec![triple(
        "urn:source:a",
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#type",
        "urn:source:D",
    )];
    assert_eq!(
        check(source.clone(), target.clone()).await.unwrap(),
        Some(true)
    );
    assert!(matches!(
        rdf_decide(
            source,
            Target::Graph(target),
            LiteralRuleSelection::default()
        )
        .await
        .unwrap(),
        Decision::Proved(false)
    ));
}

#[tokio::test]
async fn an_unproved_rdfs_target_remains_unsupported_instead_of_false() {
    let target = Triple::new(
        NamedNode::new("urn:missing:subject").unwrap(),
        NamedNode::new("urn:missing:predicate").unwrap(),
        NamedNode::new("urn:missing:object").unwrap(),
    );
    assert_eq!(check(Vec::new(), vec![target]).await.unwrap(), None);
}

#[tokio::test]
async fn checked_negative_fragments_remain_distinct_from_positive_search() {
    let target = Triple::new(
        NamedNode::new("urn:missing:subject").unwrap(),
        NamedNode::new("urn:missing:predicate").unwrap(),
        NamedNode::new("urn:missing:object").unwrap(),
    );
    assert!(matches!(
        decide(Vec::new(), Target::Graph(vec![target]))
            .await
            .unwrap(),
        Decision::Proved(false)
    ));
}

#[tokio::test]
async fn zero_supported_diagnostics_do_not_prove_source_consistency() {
    let datatype = Triple::new(
        NamedNode::new("urn:source:subject").unwrap(),
        NamedNode::new("http://www.w3.org/1999/02/22-rdf-syntax-ns#type").unwrap(),
        NamedNode::new("http://www.w3.org/2001/XMLSchema#string").unwrap(),
    );
    assert!(matches!(
        decide(vec![datatype], Target::Inconsistency).await.unwrap(),
        Decision::Unsupported
    ));
}

#[tokio::test]
async fn an_unrecognized_integer_literal_has_an_ordinary_schema_model() {
    let row = Triple::new(
        NamedNode::new("urn:source:subject").unwrap(),
        NamedNode::new("urn:source:predicate").unwrap(),
        oxrdf::Literal::new_typed_literal(
            "flargh",
            NamedNode::new("http://www.w3.org/2001/XMLSchema#integer").unwrap(),
        ),
    );
    assert!(matches!(
        decide(vec![row], Target::Inconsistency).await.unwrap(),
        Decision::Proved(false)
    ));
}

#[tokio::test]
async fn an_ordinary_class_can_also_be_a_property_without_inconsistency() {
    let property = NamedNode::new("urn:source:property").unwrap();
    let class = NamedNode::new("urn:source:class").unwrap();
    let rows = vec![
        Triple::new(
            property.clone(),
            NamedNode::new("http://www.w3.org/1999/02/22-rdf-syntax-ns#type").unwrap(),
            NamedNode::new("http://www.w3.org/1999/02/22-rdf-syntax-ns#Property").unwrap(),
        ),
        Triple::new(
            class,
            NamedNode::new("http://www.w3.org/2000/01/rdf-schema#subClassOf").unwrap(),
            property,
        ),
    ];
    assert!(matches!(
        decide(rows, Target::Inconsistency).await.unwrap(),
        Decision::Proved(false)
    ));
}
