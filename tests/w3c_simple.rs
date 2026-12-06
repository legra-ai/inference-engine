//! Pinned W3C RDF 1.2 semantic cases, with an independent test-only syntax adapter.
mod w3c_support;

#[tokio::test]
async fn inherited_semantic_suite_is_packaged_for_execution() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/rdf11-semantics/manifest.ttl");
    assert!(
        tokio::fs::try_exists(path).await.unwrap(),
        "the inherited W3C semantic suite must be available to the runner and package"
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
