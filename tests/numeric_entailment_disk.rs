//! Numeric value proofs use the selected persisted relation and payload readers.
#![cfg(feature = "oxigraph-disk-tests")]
#[allow(dead_code)]
mod selection_support;
use selection_support::selection;
#[path = "schema_disk_support/graph.rs"]
#[allow(dead_code)]
mod graph;
#[path = "disk_literal_support/mod.rs"]
mod payloads;
#[allow(dead_code)]
mod source_support;
use inference_engine::entailment::{
    EntailmentLimits, NumericProofOutcome, NumericProofSearch, NumericValueLimits,
};
use iri_rfc3987::Iri;
use oxigraph::store::Store;
use rdf_reasoning::XsdDatatype as D;
use rdf_structural_model::Literal;
use std::{
    io,
    num::{NonZeroU32, NonZeroU64},
    path::Path,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{fs, task};

async fn open(path: &Path) -> Arc<Store> {
    let path = path.to_owned();
    Arc::new(
        task::spawn_blocking(move || Store::open(path))
            .await
            .unwrap()
            .unwrap(),
    )
}
async fn row(db: &Arc<Store>, name: &str, row: [u64; 3], present: bool) {
    let db = db.clone();
    let quad = graph::quad(row, &graph::name(name));
    task::spawn_blocking(move || {
        if present {
            db.insert(&quad)?
        } else {
            db.remove(&quad)?
        };
        db.flush()
    })
    .await
    .unwrap()
    .unwrap();
}
async fn close(db: Arc<Store>) {
    task::spawn_blocking(move || {
        assert_eq!(Arc::strong_count(&db), 1);
        db.flush()?;
        drop(db);
        Ok::<_, io::Error>(())
    })
    .await
    .unwrap()
    .unwrap();
}
async fn literal(f: &mut source_support::Fixture, path: &Path, d: D, text: &str) -> u64 {
    assert!(text.len() <= 64);
    let l = Literal::typed(String::new(), Iri::parse_owned(d.iri().to_owned()).unwrap()).unwrap();
    // This fixture dictionary supplies bounded classification only; payload reads use files.
    let id = f.literal_metadata("", l.metadata().clone());
    fs::write(
        path.join(format!("{id}.json")),
        serde_json::to_vec(l.metadata()).unwrap(),
    )
    .await
    .unwrap();
    fs::write(path.join(format!("{id}.literal")), text)
        .await
        .unwrap();
    id
}
fn search() -> NumericProofSearch {
    let u = |n| NonZeroU32::new(n).unwrap();
    NumericProofSearch::new(
        selection(&[D::Integer, D::Decimal]),
        EntailmentLimits::new(u(16), u(16), u(32), NonZeroU64::new(10000).unwrap()),
        NumericValueLimits::new(64, 4096).unwrap(),
    )
}
async fn proof(
    db: &Arc<Store>,
    source: &str,
    target: &str,
    access: &payloads::Access<'_>,
) -> NumericProofOutcome {
    search()
        .check(
            &graph::Graph::new(db, graph::name(source)),
            &graph::Graph::new(db, graph::name(target)),
            access,
        )
        .await
        .unwrap()
}
#[tokio::test]
async fn persisted_numeric_reads_preserve_scope_frozen_views_reopen_and_missing_payload_errors() {
    let path = std::env::temp_dir().join(format!(
        "numeric-proof-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).await.unwrap();
    let mut f = source_support::Fixture::new();
    let a = f.iri("urn:disk:a");
    let p = f.iri("urn:disk:p");
    let one = literal(&mut f, &path, D::Integer, "01").await;
    let decimal = literal(&mut f, &path, D::Decimal, "1.0").await;
    let two = literal(&mut f, &path, D::Integer, "2").await;
    let access = payloads::Access {
        terms: &f.access,
        directory: &path,
        cancel: f.store.inner.cancel_signal.as_ref().unwrap().clone(),
    };
    let db = open(&path.join("db")).await;
    row(&db, "urn:selected", [a, p, two], true).await;
    row(&db, "urn:foreign", [a, p, one], true).await;
    row(&db, "urn:target", [a, p, decimal], true).await;
    row(&db, "urn:frozen", [a, p, two], true).await; // A stable bounded persisted fixture epoch.
    assert!(matches!(
        proof(&db, "urn:selected", "urn:target", &access).await,
        NumericProofOutcome::Unsupported(_)
    ));
    assert!(matches!(
        proof(&db, "urn:foreign", "urn:target", &access).await,
        NumericProofOutcome::Proved(_)
    ));
    row(&db, "urn:selected", [a, p, one], true).await;
    assert!(matches!(
        proof(&db, "urn:frozen", "urn:target", &access).await,
        NumericProofOutcome::Unsupported(_)
    ));
    assert!(matches!(
        proof(&db, "urn:selected", "urn:target", &access).await,
        NumericProofOutcome::Proved(_)
    ));
    row(&db, "urn:selected", [a, p, one], false).await;
    close(db).await;
    let db = open(&path.join("db")).await;
    assert!(matches!(
        proof(&db, "urn:selected", "urn:target", &access).await,
        NumericProofOutcome::Unsupported(_)
    ));
    row(&db, "urn:selected", [a, p, one], true).await;
    assert!(matches!(
        proof(&db, "urn:selected", "urn:target", &access).await,
        NumericProofOutcome::Proved(_)
    ));
    fs::remove_file(path.join(format!("{one}.literal")))
        .await
        .unwrap();
    let source = graph::Graph::new(&db, graph::name("urn:selected"));
    let target = graph::Graph::new(&db, graph::name("urn:target"));
    assert!(search().check(&source, &target, &access).await.is_err());
    drop(source);
    drop(target);
    assert!(f.store.inner.asserted.is_empty());
    assert!(f.store.inner.inferred.is_empty());
    close(db).await;
    fs::remove_dir_all(path).await.unwrap();
}

#[tokio::test]
async fn persisted_numeric_consistency_uses_only_selected_literals_through_reopen() {
    use inference_engine::{
        entailment::{
            Rdfs12FragmentLimits, Rdfs12NumericConsistencyOutcome, Rdfs12SchemaEntailment,
        },
        reasoning::NumericLiteralDiagnostic,
    };
    use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
    let path = std::env::temp_dir().join(format!(
        "numeric-model-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).await.unwrap();
    let mut f = source_support::Fixture::new();
    let a = f.iri("urn:disk:a");
    let p = f.iri("urn:disk:p");
    let good = literal(&mut f, &path, D::Integer, "01").await;
    let bad = literal(&mut f, &path, D::Integer, "flargh").await;
    let access = payloads::Access {
        terms: &f.access,
        directory: &path,
        cancel: f.store.inner.cancel_signal.as_ref().unwrap().clone(),
    };
    let db = open(&path.join("db")).await;
    row(&db, "urn:selected", [a, p, good], true).await;
    row(&db, "urn:frozen", [a, p, good], true).await;
    row(&db, "urn:foreign", [a, p, bad], true).await;
    let config = source_support::config();
    let u = |n| NonZeroU32::new(n).unwrap();
    let checker = Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            config.traversal,
            EntailmentLimits::new(u(8), u(8), u(16), NonZeroU64::new(100000).unwrap()),
            config.iri_bytes,
        ),
        config.structural,
    );
    let values = NumericValueLimits::new(64, 4096).unwrap();
    for name in ["urn:selected", "urn:frozen"] {
        assert!(matches!(
            checker
                .check_numeric_consistency(
                    &graph::Graph::new(&db, graph::name(name)),
                    &access,
                    &[N::Xsd(Xd::Integer)],
                    values
                )
                .await
                .unwrap(),
            Rdfs12NumericConsistencyOutcome::Consistent { .. }
        ));
    }
    row(&db, "urn:selected", [a, p, bad], true).await;
    let result = checker
        .check_numeric_consistency(
            &graph::Graph::new(&db, graph::name("urn:selected")),
            &access,
            &[N::Xsd(Xd::Integer)],
            values,
        )
        .await
        .unwrap();
    let Rdfs12NumericConsistencyOutcome::Inconsistent {
        diagnostic: NumericLiteralDiagnostic::SelectedLexical { occurrence, .. },
        ..
    } = result
    else {
        panic!("persisted numeric lexical witness")
    };
    assert_eq!(occurrence.root, [a, p, bad]);
    assert!(matches!(
        checker
            .check_numeric_consistency(
                &graph::Graph::new(&db, graph::name("urn:frozen")),
                &access,
                &[N::Xsd(Xd::Integer)],
                values
            )
            .await
            .unwrap(),
        Rdfs12NumericConsistencyOutcome::Consistent { .. }
    ));
    row(&db, "urn:selected", [a, p, bad], false).await;
    close(db).await;
    let db = open(&path.join("db")).await;
    assert!(matches!(
        checker
            .check_numeric_consistency(
                &graph::Graph::new(&db, graph::name("urn:selected")),
                &access,
                &[N::Xsd(Xd::Integer)],
                values
            )
            .await
            .unwrap(),
        Rdfs12NumericConsistencyOutcome::Consistent { .. }
    ));
    fs::remove_file(path.join(format!("{good}.literal")))
        .await
        .unwrap();
    assert!(
        checker
            .check_numeric_consistency(
                &graph::Graph::new(&db, graph::name("urn:selected")),
                &access,
                &[N::Xsd(Xd::Integer)],
                values
            )
            .await
            .is_err()
    );
    assert!(f.store.inner.asserted.is_empty());
    assert!(f.store.inner.inferred.is_empty());
    close(db).await;
    fs::remove_dir_all(path).await.unwrap();
}

#[tokio::test]
async fn persisted_floating_values_decide_signed_zero_and_rounding_through_reopen() {
    use inference_engine::entailment::{
        Rdfs12FragmentEntailment, Rdfs12FragmentLimits, Rdfs12FragmentOutcome,
        Rdfs12FragmentRefutation,
    };
    let path = std::env::temp_dir().join(format!(
        "floating-proof-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).await.unwrap();
    let mut f = source_support::Fixture::new();
    let a = f.iri("urn:disk:a");
    let p = f.iri("urn:disk:p");
    let zero = literal(&mut f, &path, D::Float, "0").await;
    let negative = literal(&mut f, &path, D::Float, "-0").await;
    let rounded = literal(&mut f, &path, D::Double, "9007199254740992.5").await;
    let same = literal(&mut f, &path, D::Double, "9007199254740991.5").await;
    let access = payloads::Access {
        terms: &f.access,
        directory: &path,
        cancel: f.store.inner.cancel_signal.as_ref().unwrap().clone(),
    };
    let u = |n| NonZeroU32::new(n).unwrap();
    let matching = EntailmentLimits::new(u(16), u(16), u(32), NonZeroU64::new(10000).unwrap());
    let values = NumericValueLimits::new(64, 4096).unwrap();
    let selected = [D::Float, D::Double];
    let search = NumericProofSearch::new(selection(&selected), matching, values);
    let config = source_support::config();
    let fragment = Rdfs12FragmentEntailment::new(Rdfs12FragmentLimits::new(
        config.traversal,
        matching,
        config.iri_bytes,
    ));
    let selection = selection(&selected);
    let db = open(&path.join("db")).await;
    row(&db, "urn:zero", [a, p, zero], true).await;
    row(&db, "urn:negative", [a, p, negative], true).await;
    row(&db, "urn:rounded", [a, p, rounded], true).await;
    row(&db, "urn:same", [a, p, same], true).await;
    close(db).await;
    let db = open(&path.join("db")).await;
    let graph = |name: &str| graph::Graph::new(&db, graph::name(name));
    assert!(matches!(
        search
            .check(&graph("urn:zero"), &graph("urn:negative"), &access)
            .await
            .unwrap(),
        NumericProofOutcome::Unsupported(_)
    ));
    assert!(matches!(
        fragment
            .check_numeric(
                &graph("urn:zero"),
                &graph("urn:negative"),
                &access,
                selection,
                values
            )
            .await
            .unwrap(),
        Rdfs12FragmentOutcome::NotEntailed {
            refutation: Rdfs12FragmentRefutation::OrdinaryProjection,
            ..
        }
    ));
    assert!(matches!(
        search
            .check(&graph("urn:rounded"), &graph("urn:same"), &access)
            .await
            .unwrap(),
        NumericProofOutcome::Proved(_)
    ));
    assert!(matches!(
        fragment
            .check_numeric(
                &graph("urn:rounded"),
                &graph("urn:same"),
                &access,
                selection,
                values
            )
            .await
            .unwrap(),
        Rdfs12FragmentOutcome::Entailed(_)
    ));
    fs::remove_file(path.join(format!("{negative}.literal")))
        .await
        .unwrap();
    assert!(
        fragment
            .check_numeric(
                &graph("urn:zero"),
                &graph("urn:negative"),
                &access,
                selection,
                values
            )
            .await
            .is_err()
    );
    assert!(f.store.inner.asserted.is_empty());
    assert!(f.store.inner.inferred.is_empty());
    close(db).await;
    fs::remove_dir_all(path).await.unwrap();
}

#[tokio::test]
async fn persisted_selected_families_compare_values_through_reopen() {
    use inference_engine::entailment::{
        Rdfs12FragmentEntailment, Rdfs12FragmentLimits, Rdfs12FragmentOutcome,
    };
    let path = std::env::temp_dir().join(format!(
        "family-proof-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).await.unwrap();
    let mut f = source_support::Fixture::new();
    let a = f.iri("urn:disk:a");
    let p = f.iri("urn:disk:p");
    // (graph pair, source, target, same value)
    let pairs = [
        (D::Boolean, "1", D::Boolean, "true", true),
        (D::YearMonthDuration, "P1Y", D::Duration, "P12M", true),
        (D::Token, "a", D::NcName, "a", true),
        (D::UnsignedByte, "255", D::Short, "255", true),
        (
            D::DateTime,
            "2000-01-01T12:00:00Z",
            D::DateTime,
            "2000-01-01T13:00:00+01:00",
            false,
        ),
        (D::HexBinary, "00", D::Base64Binary, "AA==", false),
    ];
    let mut rows = Vec::new();
    for (sd, s, td, t, same) in pairs {
        let source = literal(&mut f, &path, sd, s).await;
        let target = literal(&mut f, &path, td, t).await;
        rows.push(([a, p, source], [a, p, target], same));
    }
    let access = payloads::Access {
        terms: &f.access,
        directory: &path,
        cancel: f.store.inner.cancel_signal.as_ref().unwrap().clone(),
    };
    let u = |n| NonZeroU32::new(n).unwrap();
    let matching = EntailmentLimits::new(u(16), u(16), u(32), NonZeroU64::new(10000).unwrap());
    let values = NumericValueLimits::new(64, 4096).unwrap();
    let selected = [
        D::Boolean,
        D::YearMonthDuration,
        D::Duration,
        D::Token,
        D::NcName,
        D::UnsignedByte,
        D::Short,
        D::DateTime,
        D::HexBinary,
        D::Base64Binary,
    ];
    let search = NumericProofSearch::new(selection(&selected), matching, values);
    let config = source_support::config();
    let fragment = Rdfs12FragmentEntailment::new(Rdfs12FragmentLimits::new(
        config.traversal,
        matching,
        config.iri_bytes,
    ));
    let db = open(&path.join("db")).await;
    for (i, (source, target, _)) in rows.iter().enumerate() {
        row(&db, &format!("urn:source:{i}"), *source, true).await;
        row(&db, &format!("urn:target:{i}"), *target, true).await;
    }
    close(db).await;
    let db = open(&path.join("db")).await;
    for (i, (_, _, same)) in rows.iter().enumerate() {
        let source = graph::Graph::new(&db, graph::name(&format!("urn:source:{i}")));
        let target = graph::Graph::new(&db, graph::name(&format!("urn:target:{i}")));
        let proof = search.check(&source, &target, &access).await.unwrap();
        assert_eq!(
            matches!(proof, NumericProofOutcome::Proved(_)),
            *same,
            "pair {i}"
        );
        let decision = fragment
            .check_numeric(&source, &target, &access, selection(&selected), values)
            .await
            .unwrap();
        assert_eq!(
            matches!(decision, Rdfs12FragmentOutcome::Entailed(_)),
            *same,
            "pair {i}: {decision:?}"
        );
        assert_eq!(
            matches!(decision, Rdfs12FragmentOutcome::NotEntailed { .. }),
            !*same,
            "pair {i}: {decision:?}"
        );
    }
    assert!(f.store.inner.asserted.is_empty());
    assert!(f.store.inner.inferred.is_empty());
    close(db).await;
    fs::remove_dir_all(path).await.unwrap();
}
