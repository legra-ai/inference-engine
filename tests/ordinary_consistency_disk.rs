//! Model-existence decisions read only the selected immutable persisted relation.
#![cfg(feature = "oxigraph-disk-tests")]
#[allow(dead_code)]
#[path = "schema_disk_support/graph.rs"]
mod graph;
#[path = "ordinary_consistency_disk/literals.rs"]
mod literals;
#[path = "disk_literal_support/mod.rs"]
mod payloads;
#[allow(dead_code)]
mod source_support;
#[allow(dead_code)]
#[path = "schema_disk_support/store.rs"]
mod storage;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12FragmentLimits, Rdfs12SchemaConsistencyOutcome,
        Rdfs12SchemaEntailment,
    },
    reasoning::{OccurrenceLimits, RunLimits},
};
use oxigraph::store::Store;
use std::{
    io,
    num::{NonZeroU32, NonZeroU64},
    path::Path,
    sync::Arc,
};
use tokio::{fs, task};

const SELECTED: &str = "urn:consistency:selected";
const FOREIGN: &str = "urn:consistency:foreign";
struct Database(Arc<Store>);
impl Database {
    async fn open(path: &Path) -> Self {
        let path = path.to_owned();
        // Audited async boundary: native RocksDB open performs filesystem I/O.
        Self(Arc::new(
            task::spawn_blocking(move || Store::open(path))
                .await
                .unwrap()
                .unwrap(),
        ))
    }
    async fn row(&self, name: &str, row: [u64; 3], present: bool) {
        let db = self.0.clone();
        let quad = graph::quad(row, &graph::name(name));
        // Audited async boundary: one bounded native mutation and durable flush.
        task::spawn_blocking(move || {
            if present {
                db.insert(&quad)
            } else {
                db.remove(&quad)
            }?;
            db.flush()
        })
        .await
        .unwrap()
        .unwrap();
    }
    async fn snapshot(&self, epoch: u32) -> graph::Graph {
        assert!(epoch <= 2); // bounded: exactly two frozen fixture graphs, each at most three rows.
        let name = graph::name(&format!("urn:consistency:snapshot:{epoch}"));
        storage::freeze(&self.0, &graph::name(SELECTED), &name)
            .await
            .unwrap();
        graph::Graph::new(&self.0, name)
    }
    async fn close(self) {
        // Audited async boundary: final handle flush/close may perform disk I/O.
        task::spawn_blocking(move || {
            assert_eq!(
                Arc::strong_count(&self.0),
                1,
                "native reader escaped attempt"
            );
            self.0.flush()?;
            drop(self);
            Ok::<_, io::Error>(())
        })
        .await
        .unwrap()
        .unwrap();
    }
}
fn checker() -> Rdfs12SchemaEntailment {
    let u = |n| NonZeroU32::new(n).unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            OccurrenceLimits::new(u(8), n(100), n(1000)),
            EntailmentLimits::new(u(1), u(1), u(1), n(1)),
            u(4096),
        ),
        RunLimits::new(u(1), n(1), n(1)),
    )
}

#[tokio::test]
async fn selected_consistency_survives_reopen_and_changes_only_with_selected_source() {
    let path = std::env::temp_dir().join(format!("inference-consistency-{}", std::process::id()));
    fs::create_dir(&path).await.unwrap();
    let mut f = source_support::Fixture::new();
    let p = f.iri("urn:persisted:p");
    let class = f.iri("urn:persisted:C");
    let property = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#Property");
    let domain = f.iri("http://www.w3.org/2000/01/rdf-schema#domain");
    let string = f.iri("http://www.w3.org/2001/XMLSchema#string");
    let excluded = [p, domain, string];
    let db = Database::open(&path).await;
    db.row(SELECTED, [p, 1, property], true).await;
    db.row(SELECTED, [class, 2, p], true).await;
    db.row(FOREIGN, excluded, true).await;
    let frozen = db.snapshot(1).await;
    let Rdfs12SchemaConsistencyOutcome::Consistent(report) = checker()
        .check_consistency(&frozen, &f.access, 1_000_000)
        .await
        .unwrap()
    else {
        panic!("foreign graph cannot invalidate selected source");
    };
    assert_eq!(report.source_occurrences, 6);

    db.row(SELECTED, excluded, true).await;
    assert!(matches!(
        checker()
            .check_consistency(&frozen, &f.access, 1_000_000)
            .await
            .unwrap(),
        Rdfs12SchemaConsistencyOutcome::Consistent(_)
    ));
    let fresh = db.snapshot(2).await;
    assert!(matches!(
        checker()
            .check_consistency(&fresh, &f.access, 1_000_000)
            .await
            .unwrap(),
        Rdfs12SchemaConsistencyOutcome::Unsupported { .. }
    ));
    drop(frozen);
    drop(fresh);
    db.close().await;

    let db = Database::open(&path).await;
    let source = graph::Graph::new(&db.0, graph::name(SELECTED));
    assert!(matches!(
        checker()
            .check_consistency(&source, &f.access, 1_000_000)
            .await
            .unwrap(),
        Rdfs12SchemaConsistencyOutcome::Unsupported { .. }
    ));
    db.row(SELECTED, excluded, false).await;
    assert!(matches!(
        checker()
            .check_consistency(&source, &f.access, 1_000_000)
            .await
            .unwrap(),
        Rdfs12SchemaConsistencyOutcome::Consistent(_)
    ));
    drop(source);
    db.close().await;

    let db = Database::open(&path).await;
    let source = graph::Graph::new(&db.0, graph::name(SELECTED));
    assert!(matches!(
        checker()
            .check_consistency(&source, &f.access, 1_000_000)
            .await
            .unwrap(),
        Rdfs12SchemaConsistencyOutcome::Consistent(_)
    ));
    drop(source);
    db.close().await;
    assert!(
        f.store.inner.asserted.is_empty(),
        "relation reads use RocksDB, not a memory copy"
    );
    fs::remove_dir_all(path).await.unwrap();
}
