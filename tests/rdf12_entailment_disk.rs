//! RDF-regime decisions over persisted selected graphs, frozen epochs and reopen.
#![cfg(feature = "oxigraph-disk-tests")]
#[path = "schema_disk_support/graph.rs"]
#[allow(dead_code)]
mod graph;
#[path = "disk_literal_support/mod.rs"]
mod payloads;
#[allow(dead_code)]
mod source_support;
#[path = "schema_disk_support/store.rs"]
#[allow(dead_code)]
mod store;
use inference_engine::{
    entailment::{
        EntailmentLimits, NumericValueLimits, Rdf12Entailment, Rdf12EntailmentConfig,
        Rdf12EntailmentOutcome, Rdf12SelectedMap, ValueModelLimits,
    },
    reasoning::LiteralRuleSelection,
};
use iri_rfc3987::Iri;
use oxigraph::store::Store;
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as D};
use rdf_structural_model::Literal;
use std::{
    io,
    num::{NonZeroU32, NonZeroU64},
    path::Path,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{fs, task};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

async fn open(path: &Path) -> Arc<Store> {
    let path = path.to_owned();
    // Audited async boundary: opening an existing RocksDB store can read disk.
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
    // Audited async boundary: one durable fixture mutation and flush.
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
    // Audited async boundary: flush and release the only RocksDB handle.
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
fn settings() -> Rdf12EntailmentConfig {
    let source = source_support::config();
    let u = |n| NonZeroU32::new(n).unwrap();
    Rdf12EntailmentConfig {
        axioms: source.axioms,
        traversal: source.traversal,
        inspection: source.inspection,
        literals: source.literals,
        properties: NonZeroU64::new(256).unwrap(),
        conflicts: source.conflicts,
        search: EntailmentLimits::new(u(16), u(16), u(64), NonZeroU64::new(100_000).unwrap()),
        iri_bytes: source.iri_bytes,
    }
}

/// Freeze the selected source into fresh scratch and decide against a frozen target.
async fn decide(
    db: &Arc<Store>,
    selected: &[N],
    epoch: u32,
    source: &str,
    target: &str,
    metadata: &mut Option<source_support::Store>,
    access: &payloads::Access<'_>,
) -> Rdf12EntailmentOutcome<u64> {
    let frozen = graph::name(&format!("urn:rdf:epoch:{epoch}:target"));
    store::freeze(db, &graph::name(target), &frozen)
        .await
        .unwrap();
    let active = graph::name(&format!("urn:rdf:epoch:{epoch}:scratch"));
    store::freeze(db, &graph::name(source), &active)
        .await
        .unwrap();
    let mut scratch = store::Scratch::new(db, active, metadata.take().unwrap());
    let mut diagnostics = source_support::Diagnostics::default();
    let outcome = Rdf12Entailment::new(settings())
        .with_selected(Rdf12SelectedMap::new(
            LiteralRuleSelection::new(selected),
            NumericValueLimits::new(64, 4096).unwrap(),
            NonZeroU64::new(100_000).unwrap(),
            ValueModelLimits::new(
                NonZeroU32::new(256).unwrap(),
                NonZeroU32::new(256).unwrap(),
                NonZeroU64::new(4096).unwrap(),
                NonZeroU64::new(100_000).unwrap(),
            ),
        ))
        .run(
            &mut scratch,
            &graph::Graph::new(db, frozen),
            access,
            &mut diagnostics,
        )
        .await
        .unwrap();
    *metadata = Some(scratch.metadata);
    outcome
}

#[tokio::test]
async fn persisted_rdf_decisions_follow_the_selected_source_through_reopen() {
    let path = std::env::temp_dir().join(format!(
        "rdf-entailment-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).await.unwrap();
    let mut f = source_support::Fixture::new();
    let (s, p, o) = (
        f.iri("urn:disk:s"),
        f.iri("urn:disk:p"),
        f.iri("urn:disk:o"),
    );
    let other = f.iri("urn:disk:Andr%C3%A9");
    let r = f.blank(1, "r").unwrap();
    let ty = f.iri(&format!("{RDF}type"));
    let statement = f.iri(&format!("{RDF}Statement"));
    let subject = f.iri(&format!("{RDF}subject"));
    let l = Literal::typed(
        String::new(),
        Iri::parse_owned("http://www.w3.org/2001/XMLSchema#string".to_owned()).unwrap(),
    )
    .unwrap();
    let amount = f.literal_metadata("", l.metadata().clone());
    fs::write(
        path.join(format!("{amount}.json")),
        serde_json::to_vec(l.metadata()).unwrap(),
    )
    .await
    .unwrap();
    fs::write(path.join(format!("{amount}.literal")), "2000")
        .await
        .unwrap();
    let source_support::Fixture {
        store: metadata,
        access: terms,
    } = f;
    let mut metadata = Some(metadata);
    let access = payloads::Access {
        terms: &terms,
        directory: &path,
        cancel: metadata
            .as_ref()
            .unwrap()
            .inner
            .cancel_signal
            .as_ref()
            .unwrap()
            .clone(),
    };
    let db = open(&path.join("db")).await;
    row(&db, "urn:source", [s, p, o], true).await;
    row(&db, "urn:source", [s, p, amount], true).await;
    row(&db, "urn:foreign", [s, ty, statement], true).await;
    row(&db, "urn:reification", [r, ty, statement], true).await;
    row(&db, "urn:reification", [r, subject, s], true).await;
    row(&db, "urn:charmod", [other, p, amount], true).await;
    let not_entailed = |outcome: &Rdf12EntailmentOutcome<u64>| {
        matches!(outcome, Rdf12EntailmentOutcome::NotEntailed { .. })
    };
    let source = "urn:source";
    let outcome = decide(
        &db,
        &[],
        1,
        source,
        "urn:reification",
        &mut metadata,
        &access,
    )
    .await;
    assert!(not_entailed(&outcome));
    let outcome = decide(&db, &[], 2, source, "urn:charmod", &mut metadata, &access).await;
    assert!(not_entailed(&outcome));
    row(&db, source, [s, ty, statement], true).await;
    row(&db, source, [s, subject, s], true).await;
    let outcome = decide(
        &db,
        &[],
        3,
        source,
        "urn:reification",
        &mut metadata,
        &access,
    )
    .await;
    assert!(matches!(outcome, Rdf12EntailmentOutcome::Entailed(_)));
    close(db).await;
    let db = open(&path.join("db")).await;
    let outcome = decide(
        &db,
        &[],
        4,
        source,
        "urn:reification",
        &mut metadata,
        &access,
    )
    .await;
    assert!(matches!(outcome, Rdf12EntailmentOutcome::Entailed(_)));
    row(&db, source, [s, subject, s], false).await;
    let outcome = decide(
        &db,
        &[],
        5,
        source,
        "urn:reification",
        &mut metadata,
        &access,
    )
    .await;
    assert!(not_entailed(&outcome));
    fs::remove_file(path.join(format!("{amount}.literal")))
        .await
        .unwrap();
    let frozen = graph::name("urn:rdf:epoch:6:target");
    store::freeze(&db, &graph::name("urn:charmod"), &frozen)
        .await
        .unwrap();
    let active = graph::name("urn:rdf:epoch:6:scratch");
    store::freeze(&db, &graph::name(source), &active)
        .await
        .unwrap();
    let metadata = {
        let mut scratch = store::Scratch::new(&db, active, metadata.take().unwrap());
        assert!(
            Rdf12Entailment::new(settings())
                .run(
                    &mut scratch,
                    &graph::Graph::new(&db, frozen),
                    &access,
                    &mut source_support::Diagnostics::default(),
                )
                .await
                .is_err()
        );
        scratch.metadata
    };
    assert!(metadata.inner.asserted.is_empty());
    assert!(metadata.inner.inferred.is_empty());
    drop(access);
    close(db).await;
    fs::remove_dir_all(path).await.unwrap();
}

async fn payload(f: &mut source_support::Fixture, path: &Path, iri: &str, text: &str) -> u64 {
    let l = Literal::typed(String::new(), Iri::parse_owned(iri.to_owned()).unwrap()).unwrap();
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

#[tokio::test]
async fn persisted_selected_maps_decide_values_and_inconsistency_through_reopen() {
    let path = std::env::temp_dir().join(format!(
        "rdf-selected-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).await.unwrap();
    let mut f = source_support::Fixture::new();
    let (a, b) = (f.iri("urn:disk:a"), f.iri("urn:disk:b"));
    let object = payload(&mut f, &path, N::JSON_IRI, "{ \"a\":0, \"b\":1 }").await;
    let reordered = payload(&mut f, &path, N::JSON_IRI, "{ \"b\":1, \"a\":0 }").await;
    let zeros = payload(&mut f, &path, N::JSON_IRI, "[ -0, 0 ]").await;
    let swapped = payload(&mut f, &path, N::JSON_IRI, "[ 0, -0 ]").await;
    let bad = payload(&mut f, &path, N::Xsd(D::Integer).iri(), "c").await;
    let source_support::Fixture {
        store: metadata,
        access: terms,
    } = f;
    let mut metadata = Some(metadata);
    let access = payloads::Access {
        terms: &terms,
        directory: &path,
        cancel: metadata
            .as_ref()
            .unwrap()
            .inner
            .cancel_signal
            .as_ref()
            .unwrap()
            .clone(),
    };
    let db = open(&path.join("db")).await;
    row(&db, "urn:object", [a, b, object], true).await;
    row(&db, "urn:reordered", [a, b, reordered], true).await;
    row(&db, "urn:zeros", [a, b, zeros], true).await;
    row(&db, "urn:swapped", [a, b, swapped], true).await;
    close(db).await;
    let db = open(&path.join("db")).await;
    let json = [N::Json];
    let outcome = decide(
        &db,
        &json,
        1,
        "urn:object",
        "urn:reordered",
        &mut metadata,
        &access,
    )
    .await;
    assert!(
        matches!(outcome, Rdf12EntailmentOutcome::Entailed(_)),
        "{outcome:?}"
    );
    let outcome = decide(
        &db,
        &json,
        2,
        "urn:zeros",
        "urn:swapped",
        &mut metadata,
        &access,
    )
    .await;
    assert!(
        matches!(outcome, Rdf12EntailmentOutcome::NotEntailed { .. }),
        "{outcome:?}"
    );
    // Unselected, the two JSON literals are distinct opaque terms.
    let outcome = decide(
        &db,
        &[],
        3,
        "urn:object",
        "urn:reordered",
        &mut metadata,
        &access,
    )
    .await;
    assert!(
        matches!(outcome, Rdf12EntailmentOutcome::NotEntailed { .. }),
        "{outcome:?}"
    );
    row(&db, "urn:object", [a, b, bad], true).await;
    let integer = [N::Json, N::Xsd(D::Integer)];
    let outcome = decide(
        &db,
        &integer,
        4,
        "urn:object",
        "urn:reordered",
        &mut metadata,
        &access,
    )
    .await;
    assert!(
        matches!(outcome, Rdf12EntailmentOutcome::Inconsistent(_)),
        "{outcome:?}"
    );
    let metadata = metadata.take().unwrap();
    assert!(metadata.inner.asserted.is_empty());
    drop(access);
    close(db).await;
    fs::remove_dir_all(path).await.unwrap();
}

#[tokio::test]
async fn persisted_boolean_resources_exhaust_named_truth_values_through_reopen() {
    let path = std::env::temp_dir().join(format!(
        "rdf-values-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).await.unwrap();
    let mut f = source_support::Fixture::new();
    let (s, t, p, a) = (
        f.iri("urn:disk:s"),
        f.iri("urn:disk:t"),
        f.iri("urn:disk:p"),
        f.iri("urn:disk:a"),
    );
    let ty = f.iri(&format!("{RDF}type"));
    let boolean = f.iri(N::Xsd(D::Boolean).iri());
    let x = f.blank(1, "x").unwrap();
    let yes = payload(&mut f, &path, N::Xsd(D::Boolean).iri(), "true").await;
    let no = payload(&mut f, &path, N::Xsd(D::Boolean).iri(), "0").await;
    let source_support::Fixture {
        store: metadata,
        access: terms,
    } = f;
    let mut metadata = Some(metadata);
    let access = payloads::Access {
        terms: &terms,
        directory: &path,
        cancel: metadata
            .as_ref()
            .unwrap()
            .inner
            .cancel_signal
            .as_ref()
            .unwrap()
            .clone(),
    };
    let db = open(&path.join("db")).await;
    for triple in [[s, p, a], [a, ty, boolean], [t, p, yes], [t, p, no]] {
        row(&db, "urn:source", triple, true).await;
    }
    row(&db, "urn:target", [t, p, x], true).await;
    row(&db, "urn:target", [s, p, x], true).await;
    close(db).await;
    let db = open(&path.join("db")).await;
    let boolean_map = [N::Xsd(D::Boolean)];
    let outcome = decide(
        &db,
        &boolean_map,
        1,
        "urn:source",
        "urn:target",
        &mut metadata,
        &access,
    )
    .await;
    assert!(
        matches!(&outcome, Rdf12EntailmentOutcome::Entailed(report) if report.selected.models == 2),
        "{outcome:?}"
    );
    // Without `false` named, `ex:a` may be the unnamed truth value.
    row(&db, "urn:source", [t, p, no], false).await;
    close(db).await;
    let db = open(&path.join("db")).await;
    let outcome = decide(
        &db,
        &boolean_map,
        2,
        "urn:source",
        "urn:target",
        &mut metadata,
        &access,
    )
    .await;
    assert!(
        matches!(outcome, Rdf12EntailmentOutcome::NotEntailed { .. }),
        "{outcome:?}"
    );
    let metadata = metadata.take().unwrap();
    assert!(metadata.inner.asserted.is_empty());
    drop(access);
    close(db).await;
    fs::remove_dir_all(path).await.unwrap();
}
