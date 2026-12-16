//! Persisted selected graphs and independently streamed, persisted literal payloads.
use super::payloads::Access;
use super::*;
use inference_engine::reasoning::Rdf12SourceDiagnostic;
use rdf_structural_model::Literal;

async fn literal(directory: &Path, key: u64, payload: &[u8]) {
    assert!(payload.len() <= 64); // bounded fixture values; production readers supply their own limits.
    let metadata = serde_json::to_vec(Literal::string("").metadata()).unwrap();
    assert!(metadata.len() <= 4096);
    fs::write(directory.join(format!("{key}.json")), metadata)
        .await
        .unwrap();
    fs::write(directory.join(format!("{key}.literal")), payload)
        .await
        .unwrap();
}

#[tokio::test]
async fn selected_persisted_literals_preserve_frozen_scope_and_reopen() {
    let path = std::env::temp_dir().join(format!("inference-literal-model-{}", std::process::id()));
    fs::create_dir(&path).await.unwrap();
    let mut f = source_support::Fixture::new();
    let a = f.iri("urn:disk-literal:a");
    let p = f.iri("urn:disk-literal:p");
    // The term fixture supplies bounded IDs/metadata classification, not lexical storage.
    let good = f.literal("");
    let bad = f.literal("");
    literal(&path, good, b"valid").await;
    literal(&path, bad, b"\0").await;
    let access = Access {
        terms: &f.access,
        directory: &path,
        cancel: f.store.inner.cancel_signal.as_ref().unwrap().clone(),
    };
    let db = Database::open(&path.join("db")).await;
    db.row(SELECTED, [a, p, good], true).await;
    db.row(FOREIGN, [a, p, bad], true).await;
    let frozen = db.snapshot(1).await;
    let Rdfs12SchemaConsistencyOutcome::Consistent(report) = checker()
        .check_consistency(&frozen, &access, 5)
        .await
        .unwrap()
    else {
        panic!("selected valid payload");
    };
    assert_eq!((report.literal_occurrences, report.lexical_bytes), (1, 5));

    db.row(SELECTED, [a, p, bad], true).await;
    assert!(matches!(
        checker()
            .check_consistency(&frozen, &access, 5)
            .await
            .unwrap(),
        Rdfs12SchemaConsistencyOutcome::Consistent(_)
    ));
    let fresh = graph::Graph::new(&db.0, graph::name(SELECTED));
    let Rdfs12SchemaConsistencyOutcome::Inconsistent {
        diagnostic: Rdf12SourceDiagnostic::IllTypedLiteral { occurrence, .. },
        ..
    } = checker()
        .check_consistency(&fresh, &access, 6)
        .await
        .unwrap()
    else {
        panic!("selected ill-typed payload must be observed");
    };
    assert_eq!(occurrence.literal, bad);
    drop(fresh);
    drop(frozen);
    db.row(SELECTED, [a, p, bad], false).await;
    db.close().await;

    let db = Database::open(&path.join("db")).await;
    let selected = graph::Graph::new(&db.0, graph::name(SELECTED));
    assert!(matches!(
        checker()
            .check_consistency(&selected, &access, 5)
            .await
            .unwrap(),
        Rdfs12SchemaConsistencyOutcome::Consistent(_)
    ));
    drop(selected);
    // Missing persisted payloads are hard I/O failures after reopening, not consistency.
    fs::remove_file(path.join(format!("{good}.literal")))
        .await
        .unwrap();
    let selected = graph::Graph::new(&db.0, graph::name(SELECTED));
    assert!(
        checker()
            .check_consistency(&selected, &access, 5)
            .await
            .is_err()
    );
    drop(selected);
    // A malformed persisted descriptor also fails before opening the lexical payload.
    fs::write(path.join(format!("{good}.literal")), b"valid")
        .await
        .unwrap();
    fs::write(path.join(format!("{good}.json")), b"{")
        .await
        .unwrap();
    let selected = graph::Graph::new(&db.0, graph::name(SELECTED));
    assert!(
        checker()
            .check_consistency(&selected, &access, 5)
            .await
            .is_err()
    );
    drop(selected);
    db.close().await;
    fs::remove_dir_all(path).await.unwrap();
}
