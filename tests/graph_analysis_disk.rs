//! Actual persisted catalog/graph reads; small fixed data is not a scalability certificate.
#![cfg(feature = "oxigraph-disk-tests")]
mod graph_analysis_disk_support;
use graph_analysis_disk_support::{Fault, Snapshot, blank, empty, named, selected};
use inference_engine::{
    graph_analysis::{GraphInspector, GraphSelection},
    reasoning::OccurrenceLimits,
};
use std::num::{NonZeroU32, NonZeroU64};
use tokio::fs;
fn inspector() -> GraphInspector {
    GraphInspector::new(
        NonZeroU64::new(1000).unwrap(),
        OccurrenceLimits::new(
            NonZeroU32::new(8).unwrap(),
            NonZeroU64::new(100).unwrap(),
            NonZeroU64::new(1000).unwrap(),
        ),
    )
}

#[tokio::test]
async fn reopened_disk_dataset_keeps_empty_graphs_default_scope_and_nested_terms() {
    let root = std::env::temp_dir().join(format!("rdf-graph-inspection-{}", std::process::id()));
    Snapshot::create(&root).await.unwrap();
    for _ in 0..2 {
        let source = Snapshot::open(&root, Fault::None).await.unwrap();
        let i = inspector();
        assert!(i.has_named_graph(&source, &empty()).await.unwrap());
        assert!(i.has_named_graph(&source, &blank()).await.unwrap());
        assert!(
            !i.has_named_graph(&source, &named("urn:graph:absent").into())
                .await
                .unwrap()
        );
        assert!(
            i.is_ground(&source, &GraphSelection::Named(empty()))
                .await
                .unwrap()
        );
        assert!(
            !i.contains_node(&source, &GraphSelection::Named(empty()), &1)
                .await
                .unwrap()
        );
        assert!(
            i.contains_node(&source, &GraphSelection::Default, &1)
                .await
                .unwrap()
        );
        assert!(
            !i.contains_node(&source, &GraphSelection::Named(selected()), &1)
                .await
                .unwrap()
        );
        assert!(
            i.contains_node(&source, &GraphSelection::Named(selected()), &6)
                .await
                .unwrap()
        );
        assert!(
            !i.contains_node(&source, &GraphSelection::Default, &6)
                .await
                .unwrap()
        );
        assert!(
            i.contains_occurrence(&source, &GraphSelection::Default, &6)
                .await
                .unwrap()
        );
        assert!(
            i.contains_node(&source, &GraphSelection::Named(selected()), &7)
                .await
                .unwrap()
        );
        // A literal datatype IRI is metadata, not a term occurrence or graph node.
        assert!(
            !i.contains_occurrence(&source, &GraphSelection::Named(selected()), &8)
                .await
                .unwrap()
        );
        assert!(
            !i.contains_node(&source, &GraphSelection::Named(selected()), &8)
                .await
                .unwrap()
        );
        assert!(
            !i.is_ground(&source, &GraphSelection::Default)
                .await
                .unwrap()
        );
        assert!(
            i.is_ground(&source, &GraphSelection::Named(blank()))
                .await
                .unwrap()
        );
        source.close().await.unwrap();
    }
    fs::remove_dir_all(root).await.unwrap();
}

#[tokio::test]
async fn late_disk_cursor_failures_and_eof_cancellation_cannot_return_success() {
    let root =
        std::env::temp_dir().join(format!("rdf-graph-inspection-fault-{}", std::process::id()));
    Snapshot::create(&root).await.unwrap();
    let i = inspector();
    for fault in [Fault::ErrorAtEof, Fault::CancelAtEof] {
        let source = Snapshot::open(&root, fault).await.unwrap();
        assert!(i.has_named_graph(&source, &empty()).await.is_err());
        source.close().await.unwrap();
        let source = Snapshot::open(&root, fault).await.unwrap();
        assert!(
            i.contains_node(&source, &GraphSelection::Default, &1)
                .await
                .is_err()
        );
        source.close().await.unwrap();
        let source = Snapshot::open(&root, fault).await.unwrap();
        assert!(
            i.is_ground(&source, &GraphSelection::Default)
                .await
                .is_err()
        );
        source.close().await.unwrap();
    }
    fs::remove_dir_all(root).await.unwrap();
}
