//! Pinned W3C RDF 1.2 semantic cases, with an independent test-only syntax adapter.
mod w3c_support;

#[tokio::test]
async fn inherited_semantic_suite_is_packaged_for_execution() {
    let report = w3c_support::run_inherited().await;
    eprintln!(
        "INHERITED_REPORT={}",
        serde_json::to_string(&report).unwrap()
    );
    assert_eq!(report.total(), 48);
    assert_eq!(report.failed(), 0);
    assert_eq!(report.errors(), 0);
    assert_eq!(report.passed(), 22);
    assert_eq!(report.unsupported(), 26);
    assert_eq!(report.passed() + report.unsupported(), 48);
    let baseline = serde_json::from_str(include_str!("rdf11-inherited-baseline.json")).unwrap();
    assert_eq!(
        report, baseline,
        "update the measured matrix only after qualifying each changed decision"
    );
    assert_eq!(
        report.rdf_positive_proofs(),
        2,
        "a simple proof also proves an RDF entailment"
    );
}

#[tokio::test]
async fn w3c_rdf12_simple_entailment() {
    let report = w3c_support::run_simple().await;
    assert_eq!(
        report.passed, 18,
        "the pinned supported partition must not shrink"
    );
    assert_eq!(
        report.unsupported_datatypes,
        ["opaque-literal"],
        "additional datatype recognition must be explicit"
    );
    assert!(report.unsupported_decisions.is_empty());
}

#[tokio::test]
async fn w3c_rdf12_default_map_rdfs_entailment() {
    let report = w3c_support::run_rdfs().await;
    assert_eq!(
        report.passed, 2,
        "execute the manifest's default-map RDFS partition"
    );
    assert!(report.unsupported_datatypes.is_empty());
    assert!(report.unsupported_decisions.is_empty());
}

#[tokio::test]
async fn w3c_rdf12_extra_datatype_maps_are_explicitly_unsupported() {
    let report = w3c_support::run_rdf().await;
    assert_eq!(report.passed, 0);
    assert_eq!(report.unsupported_datatypes.len(), 8);
    assert!(report.unsupported_decisions.is_empty());
}
