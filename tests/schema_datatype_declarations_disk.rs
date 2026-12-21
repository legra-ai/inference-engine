//! Fixed-datatype declarations and subproperty paths over persisted graphs and reopen.
#![cfg(feature = "oxigraph-disk-tests")]
#[path = "schema_disk_support/graph.rs"]
#[allow(dead_code)]
mod graph;
#[allow(dead_code)]
mod source_support;
#[path = "schema_disk_support/store.rs"]
#[allow(dead_code)]
mod store;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12FragmentLimits, Rdfs12SchemaEntailment, Rdfs12SchemaOutcome,
        Rdfs12SchemaRefutation, ValueModelLimits,
    },
    reasoning::{OccurrenceLimits, RunLimits},
};
use oxigraph::store::Store;
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
use std::{
    io,
    num::{NonZeroU32, NonZeroU64},
    path::Path,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{fs, task};

const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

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
fn checker() -> Rdfs12SchemaEntailment {
    let u = |n| NonZeroU32::new(n).unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            OccurrenceLimits::new(u(16), n(1000), n(10000)),
            EntailmentLimits::new(u(32), u(32), u(128), n(100_000)),
            u(4096),
        ),
        RunLimits::new(u(32), n(256), n(100_000)),
    )
}

/// Freeze the selected source into fresh scratch and decide against a frozen target.
async fn decide(
    db: &Arc<Store>,
    epoch: u32,
    metadata: &mut Option<source_support::Store>,
    access: &source_support::Access,
) -> Rdfs12SchemaOutcome<u64> {
    let source = graph::name(&format!("urn:dt:epoch:{epoch}:source"));
    store::freeze(db, &graph::name("urn:source"), &source)
        .await
        .unwrap();
    let target = graph::name(&format!("urn:dt:epoch:{epoch}:target"));
    store::freeze(db, &graph::name("urn:target"), &target)
        .await
        .unwrap();
    let active = graph::name(&format!("urn:dt:epoch:{epoch}:scratch"));
    store::freeze(db, &source, &active).await.unwrap();
    let mut scratch = store::Scratch::new(db, active, metadata.take().unwrap());
    let outcome = checker()
        .run_selected(
            &graph::Graph::new(db, source),
            &mut scratch,
            &graph::Graph::new(db, target),
            access,
            &[N::Xsd(Xd::Integer)],
            ValueModelLimits::new(
                NonZeroU32::new(16).unwrap(),
                NonZeroU32::MIN,
                NonZeroU64::new(256).unwrap(),
                NonZeroU64::new(256).unwrap(),
            ),
        )
        .await
        .unwrap();
    *metadata = Some(scratch.metadata);
    outcome
}

#[tokio::test]
async fn persisted_datatype_ranges_follow_the_selected_extension_through_reopen() {
    let path = std::env::temp_dir().join(format!(
        "schema-datatype-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).await.unwrap();
    let mut f = source_support::Fixture::new();
    let (p, q) = (f.iri("urn:disk:p"), f.iri("urn:disk:q"));
    let (a, b) = (f.iri("urn:disk:a"), f.iri("urn:disk:b"));
    let range = f.iri(&format!("{RDFS}range"));
    let sp = f.iri(&format!("{RDFS}subPropertyOf"));
    let integer = f.iri(&format!("{XSD}integer"));
    let string = f.iri(&format!("{XSD}string"));
    let source_support::Fixture {
        store: metadata,
        access,
    } = f;
    let mut metadata = Some(metadata);
    let db = open(&path.join("db")).await;
    row(&db, "urn:source", [p, range, integer], true).await;
    row(&db, "urn:source", [p, range, string], true).await;
    row(&db, "urn:target", [p, sp, q], true).await;
    let absent = |outcome: &Rdfs12SchemaOutcome<u64>| {
        matches!(
            outcome,
            Rdfs12SchemaOutcome::NotEntailed {
                refutation: Rdfs12SchemaRefutation::AbsentSubpropertyPath { .. },
                ..
            }
        )
    };
    assert!(absent(&decide(&db, 1, &mut metadata, &access).await));
    row(&db, "urn:source", [a, p, b], true).await;
    let used = decide(&db, 2, &mut metadata, &access).await;
    // `b` would denote a value of two disjoint datatypes.
    assert!(
        matches!(used, Rdfs12SchemaOutcome::Inconsistent { .. }),
        "{used:?}"
    );
    close(db).await;
    let db = open(&path.join("db")).await;
    row(&db, "urn:source", [a, p, b], false).await;
    assert!(absent(&decide(&db, 3, &mut metadata, &access).await));
    row(&db, "urn:source", [p, sp, q], true).await;
    let bridged = decide(&db, 4, &mut metadata, &access).await;
    assert!(!matches!(bridged, Rdfs12SchemaOutcome::NotEntailed { .. }));
    let metadata = metadata.unwrap();
    assert!(metadata.inner.asserted.is_empty());
    assert!(metadata.inner.inferred.is_empty());
    close(db).await;
    fs::remove_dir_all(path).await.unwrap();
}
