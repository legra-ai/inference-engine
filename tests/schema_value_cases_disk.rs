//! RDFS value cases over persisted graphs: every case closes in its own named graph.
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
        ValueModelLimits,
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
    let source = graph::name(&format!("urn:vc:epoch:{epoch}:source"));
    store::freeze(db, &graph::name("urn:source"), &source)
        .await
        .unwrap();
    let target = graph::name(&format!("urn:vc:epoch:{epoch}:target"));
    store::freeze(db, &graph::name("urn:target"), &target)
        .await
        .unwrap();
    let active = graph::name(&format!("urn:vc:epoch:{epoch}:scratch"));
    store::freeze(db, &source, &active).await.unwrap();
    let mut scratch = store::Scratch::new(db, active, metadata.take().unwrap());
    let outcome = checker()
        .run_selected(
            &graph::Graph::new(db, source),
            &mut scratch,
            &graph::Graph::new(db, target),
            access,
            &[
                N::Xsd(Xd::Boolean),
                N::Xsd(Xd::YearMonthDuration),
                N::Xsd(Xd::DayTimeDuration),
            ],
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
async fn persisted_value_cases_close_separately_through_reopen() {
    let path = std::env::temp_dir().join(format!(
        "schema-values-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&path).await.unwrap();
    let mut f = source_support::Fixture::new();
    let [p, s, e, a, b, c, d, q, r, u, v] = ["p", "s", "e", "a", "b", "c", "d", "q", "r", "u", "v"]
        .map(|name| f.iri(&format!("urn:disk:{name}")));
    let x = f.blank(1, "x").unwrap();
    let range = f.iri(&format!("{RDFS}range"));
    let sp = f.iri(&format!("{RDFS}subPropertyOf"));
    let boolean = f.iri(Xd::Boolean.iri());
    let durations = [Xd::YearMonthDuration, Xd::DayTimeDuration].map(|d| f.iri(d.iri()));
    let source_support::Fixture {
        store: metadata,
        access,
    } = f;
    let mut metadata = Some(metadata);
    let db = open(&path.join("db")).await;
    for triple in [[p, range, boolean], [s, p, a], [s, p, b], [s, p, c]] {
        row(&db, "urn:source", triple, true).await;
    }
    for triple in [[a, e, b], [b, e, c]] {
        row(&db, "urn:source", triple, true).await;
    }
    // The missing edge exists only in a foreign graph.
    row(&db, "urn:foreign", [c, e, a], true).await;
    row(&db, "urn:target", [x, e, x], true).await;
    let open_triangle = decide(&db, 1, &mut metadata, &access).await;
    assert!(
        matches!(open_triangle, Rdfs12SchemaOutcome::NotEntailed { .. }),
        "{open_triangle:?}"
    );
    row(&db, "urn:source", [c, e, a], true).await;
    close(db).await;
    let db = open(&path.join("db")).await;
    // Three truth values: two of them are equal, so some edge is a loop.
    let closed = decide(&db, 2, &mut metadata, &access).await;
    assert_eq!(cases(&closed), 4);
    row(&db, "urn:source", [c, e, a], false).await;
    let deleted = decide(&db, 3, &mut metadata, &access).await;
    assert!(
        matches!(deleted, Rdfs12SchemaOutcome::NotEntailed { .. }),
        "{deleted:?}"
    );
    // The zero duration is one value: `d` and `q` are one property below `r`.
    row(&db, "urn:target", [x, e, x], false).await;
    row(&db, "urn:target", [u, r, v], true).await;
    for triple in [[a, e, b], [b, e, c], [s, p, a], [s, p, b], [s, p, c]] {
        row(&db, "urn:source", triple, false).await;
    }
    for triple in [
        [p, range, durations[0]],
        [p, range, durations[1]],
        [s, p, d],
        [s, p, q],
        [q, sp, r],
        [u, d, v],
    ] {
        row(&db, "urn:source", triple, true).await;
    }
    row(&db, "urn:source", [p, range, boolean], false).await;
    let equated = decide(&db, 4, &mut metadata, &access).await;
    assert_eq!(cases(&equated), 1);
    let metadata = metadata.unwrap();
    assert!(metadata.inner.asserted.is_empty());
    assert!(metadata.inner.inferred.is_empty());
    close(db).await;
    fs::remove_dir_all(path).await.unwrap();
}

#[track_caller]
fn cases(outcome: &Rdfs12SchemaOutcome<u64>) -> u64 {
    let Rdfs12SchemaOutcome::Entailed(report) = outcome else {
        panic!("{outcome:?}");
    };
    report.values.cases
}
