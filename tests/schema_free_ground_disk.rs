//! Actual on-disk Oxigraph graph selection, durable reopen and deletion invalidation.
#![cfg(feature = "oxigraph-disk-tests")]
mod disk_ground_support;
use disk_ground_support::DiskFixture;
use inference_engine::{
    entailment::{
        EntailmentLimits, SchemaFreeGroundEntailment, SchemaFreeGroundLimits,
        SchemaFreeGroundOutcome,
    },
    reasoning::OccurrenceLimits,
};
use std::{
    num::{NonZeroU32, NonZeroU64},
    time::{SystemTime, UNIX_EPOCH},
};
fn checker() -> SchemaFreeGroundEntailment {
    SchemaFreeGroundEntailment::new(SchemaFreeGroundLimits::new(
        OccurrenceLimits::new(
            NonZeroU32::new(8).unwrap(),
            NonZeroU64::new(1000).unwrap(),
            NonZeroU64::new(10000).unwrap(),
        ),
        EntailmentLimits::new(
            NonZeroU32::new(16).unwrap(),
            NonZeroU32::new(16).unwrap(),
            NonZeroU32::new(64).unwrap(),
            NonZeroU64::new(10000).unwrap(),
        ),
        NonZeroU32::new(4096).unwrap(),
    ))
}
#[tokio::test]
async fn persisted_named_graphs_reopen_with_the_same_ground_decisions_after_insert_and_delete() {
    let path = std::env::temp_dir().join(format!(
        "inference-ground-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let fixture = DiskFixture::try_new(path).await.unwrap();
    let (content, quote, count) = fixture.check(&checker()).await.unwrap();
    assert!(matches!(content, SchemaFreeGroundOutcome::NotEntailed(_)));
    assert!(matches!(quote, SchemaFreeGroundOutcome::Entailed(_)));
    assert_eq!(count, 5); // Includes the unselected assertion and unselected RDFS schema.
    fixture.assert_content(true).await.unwrap();
    let (content, quote, count) = fixture.check(&checker()).await.unwrap();
    assert!(matches!(content, SchemaFreeGroundOutcome::Entailed(_)));
    assert!(matches!(quote, SchemaFreeGroundOutcome::Entailed(_)));
    assert_eq!(count, 6);
    fixture.assert_content(false).await.unwrap();
    let (content, quote, count) = fixture.check(&checker()).await.unwrap();
    assert!(matches!(content, SchemaFreeGroundOutcome::NotEntailed(_)));
    assert!(matches!(quote, SchemaFreeGroundOutcome::Entailed(_)));
    assert_eq!(count, 5);
    fixture.remove().await.unwrap();
}
