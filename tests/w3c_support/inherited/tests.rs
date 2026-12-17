use super::{Observation, Query, Reason, Regime, Request, graph_decision};
use oxrdf::{NamedNode, Triple};
use rdf_reasoning::Rdf12Datatype;

fn request(recognized: Vec<String>, unrecognized: Vec<String>) -> Request {
    Request {
        regime: Regime::Rdfs,
        recognized,
        unrecognized,
        input: String::new(),
        query: Query::Inconsistency,
    }
}
#[test]
fn mandatory_subsets_and_explicit_opaque_requests_fit_the_default_map() {
    // bounded: the three fixed mandatory datatype IRIs, no graph data.
    let recognized = Rdf12Datatype::ALL
        .iter()
        .map(|d| d.iri().to_owned())
        .collect();
    assert!(
        request(
            recognized,
            vec!["http://www.w3.org/2001/XMLSchema#integer".to_owned()]
        )
        .default_map()
    );
    assert!(request(vec![Rdf12Datatype::String.iri().to_owned()], vec![]).default_map());
}
#[test]
fn the_default_map_excludes_numeric_recognition_and_cannot_disable_mandatory_types() {
    assert!(
        !request(
            vec!["http://www.w3.org/2001/XMLSchema#integer".to_owned()],
            vec![]
        )
        .default_map()
    );
    assert!(!request(vec![], vec![Rdf12Datatype::String.iri().to_owned()]).default_map());
}
fn triple(s: &str, p: &str, o: &str) -> Triple {
    Triple::new(
        NamedNode::new(s).unwrap(),
        NamedNode::new(p).unwrap(),
        NamedNode::new(o).unwrap(),
    )
}
#[tokio::test]
async fn a_checked_rdfs_countermodel_can_refute_an_rdf_request() {
    let source = vec![triple("urn:source:a", "urn:source:p", "urn:source:b")];
    let target = vec![triple("urn:source:other", "urn:source:p", "urn:source:b")];
    assert!(matches!(
        graph_decision(Regime::Rdf, source, target).await,
        Observation::Decided(false)
    ));
}
#[tokio::test]
async fn an_rdfs_positive_proof_cannot_be_promoted_to_an_rdf_positive_proof() {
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
        super::rdfs::check(source.clone(), target.clone())
            .await
            .unwrap(),
        Some(true)
    );
    assert!(matches!(
        graph_decision(Regime::Rdf, source, target).await,
        Observation::Unsupported(Reason::Regime)
    ));
}

const XML: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#XMLLiteral";
fn numeric(numeric: Vec<xsd_datatypes::XsdNumericDatatype>) -> super::Selection {
    super::Selection {
        numeric,
        xml_literal: false,
    }
}
#[test]
fn numeric_requests_select_only_explicit_supported_operations() {
    use xsd_datatypes::XsdNumericDatatype as D;
    assert_eq!(
        request(vec![D::Integer.iri().into()], vec![D::Decimal.iri().into()]).numeric_selection(),
        Some(numeric(vec![D::Integer]))
    );
    assert_eq!(
        request(
            vec![D::Decimal.iri().into(), D::Integer.iri().into()],
            vec![]
        )
        .numeric_selection(),
        Some(numeric(vec![D::Integer, D::Decimal]))
    );
    assert_eq!(
        request(vec![D::Double.iri().into(), D::Float.iri().into()], vec![]).numeric_selection(),
        Some(numeric(vec![D::Float, D::Double]))
    );
    assert_eq!(
        request(vec![D::Int.iri().into()], vec![]).numeric_selection(),
        Some(numeric(vec![D::Int]))
    );
    assert_eq!(
        request(vec![XML.into()], vec![]).numeric_selection(),
        Some(super::Selection {
            numeric: vec![],
            xml_literal: true
        })
    );
    for r in [
        request(vec![D::Long.iri().into()], vec![]),
        request(vec![D::Float.iri().into()], vec![D::Float.iri().into()]),
        request(vec![D::Integer.iri().into()], vec![D::Integer.iri().into()]),
        request(vec![XML.into()], vec![XML.into()]),
        request(vec![D::Short.iri().into()], vec![]),
        request(
            vec![D::Integer.iri().into()],
            vec![Rdf12Datatype::String.iri().into()],
        ),
    ] {
        assert!(r.numeric_selection().is_none());
    }
}

#[tokio::test]
async fn requested_numeric_cases_have_real_decisions() {
    let report = super::run().await;
    let numeric = [
        "http://www.w3.org/2001/XMLSchema#integer",
        "http://www.w3.org/2001/XMLSchema#decimal",
        "http://www.w3.org/2001/XMLSchema#float",
        "http://www.w3.org/2001/XMLSchema#double",
        "http://www.w3.org/2001/XMLSchema#int",
        XML,
    ];
    // Request descriptors select the tested partition; expected booleans only
    // grade actual executor observations inside run(), never choose its phases.
    let selected: Vec<_> = report
        .cases
        .iter()
        .filter(|row| {
            !row.recognized.is_empty()
                && row
                    .recognized
                    .iter()
                    .all(|iri| numeric.contains(&iri.as_str()))
        })
        .collect();
    assert_eq!(selected.len(), 19);
    let unresolved: Vec<_> = selected
        .iter()
        .filter(|row| !matches!(row.result, super::Status::Pass { .. }))
        .map(|row| (&row.name, &row.result))
        .collect();
    assert!(
        unresolved.is_empty(),
        "actual numerical decisions: {unresolved:?}"
    );
}
