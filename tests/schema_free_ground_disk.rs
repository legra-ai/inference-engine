//! Actual on-disk Oxigraph graph selection, durable reopen and deletion invalidation.
#![cfg(feature = "oxigraph-disk-tests")]
mod disk_ground_support;
use disk_ground_support::DiskFixture;
use inference_engine::{
    entailment::{EntailmentLimits, SchemaFreeEntailment, SchemaFreeLimits, SchemaFreeOutcome},
    reasoning::OccurrenceLimits,
};
use std::{
    num::{NonZeroU32, NonZeroU64},
    time::{SystemTime, UNIX_EPOCH},
};
fn checker() -> SchemaFreeEntailment {
    SchemaFreeEntailment::new(SchemaFreeLimits::new(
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
    assert!(matches!(content, SchemaFreeOutcome::NotEntailed { .. }));
    assert!(matches!(quote, SchemaFreeOutcome::Entailed(_)));
    assert_eq!(count, 5); // Includes the unselected assertion and unselected RDFS schema.
    fixture.assert_content(true).await.unwrap();
    let (content, quote, count) = fixture.check(&checker()).await.unwrap();
    assert!(matches!(content, SchemaFreeOutcome::Entailed(_)));
    assert!(matches!(quote, SchemaFreeOutcome::Entailed(_)));
    assert_eq!(count, 6);
    fixture.assert_content(false).await.unwrap();
    let (content, quote, count) = fixture.check(&checker()).await.unwrap();
    assert!(matches!(content, SchemaFreeOutcome::NotEntailed { .. }));
    assert!(matches!(quote, SchemaFreeOutcome::Entailed(_)));
    assert_eq!(count, 5);
    fixture.remove().await.unwrap();
}

#[tokio::test]
async fn persisted_projection_keeps_shared_blank_conflicts_and_standard_tail_uncertainty() {
    let path = std::env::temp_dir().join(format!(
        "inference-projection-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let fixture = DiskFixture::try_new_projection(path).await.unwrap();
    let (full, ordinary, count) = fixture.check_projection(&checker()).await.unwrap();
    assert!(matches!(full, SchemaFreeOutcome::NotEntailed { .. }));
    assert!(matches!(ordinary, SchemaFreeOutcome::NotEntailed { .. }));
    assert_eq!(count, 9);
    fixture.align_quotes(true).await.unwrap();
    let (full, ordinary, count) = fixture.check_projection(&checker()).await.unwrap();
    assert!(matches!(full, SchemaFreeOutcome::Unsupported { .. }));
    assert!(matches!(ordinary, SchemaFreeOutcome::Entailed(_)));
    assert_eq!(count, 9);
    fixture.align_quotes(false).await.unwrap();
    let (full, ordinary, count) = fixture.check_projection(&checker()).await.unwrap();
    assert!(matches!(full, SchemaFreeOutcome::NotEntailed { .. }));
    assert!(matches!(ordinary, SchemaFreeOutcome::NotEntailed { .. }));
    assert_eq!(count, 9);
    fixture.remove().await.unwrap();
}

#[tokio::test]
async fn persisted_default_datatype_certificates_invalidate_when_source_admission_changes() {
    use inference_engine::entailment::{SchemaFreeRefutation, SchemaFreeRestriction};
    let path = std::env::temp_dir().join(format!(
        "inference-datatype-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let fixture = DiskFixture::try_new_datatype(path).await.unwrap();
    let (results, count) = fixture.check_datatypes(&checker()).await.unwrap();
    assert_eq!(count, 5);
    for result in results {
        assert!(matches!(
            result,
            SchemaFreeOutcome::NotEntailed {
                refutation: SchemaFreeRefutation::DefaultDatatypeMembership { .. },
                ..
            }
        ));
    }
    fixture.assert_datatype_membership(true).await.unwrap();
    let (results, count) = fixture.check_datatypes(&checker()).await.unwrap();
    assert_eq!(count, 6);
    for result in results {
        assert!(matches!(
            result,
            SchemaFreeOutcome::Unsupported {
                restriction: SchemaFreeRestriction::ReservedSourceVocabulary,
                ..
            }
        ));
    }
    fixture.assert_datatype_membership(false).await.unwrap();
    let (results, count) = fixture.check_datatypes(&checker()).await.unwrap();
    assert_eq!(count, 5);
    for result in results {
        assert!(matches!(
            result,
            SchemaFreeOutcome::NotEntailed {
                refutation: SchemaFreeRefutation::DefaultDatatypeMembership { .. },
                ..
            }
        ));
    }
    fixture.remove().await.unwrap();
}

#[tokio::test]
async fn persisted_property_search_uses_selected_root_and_nested_occurrence_scope() {
    use inference_engine::entailment::SchemaFreeRefutation;
    let path = std::env::temp_dir().join(format!(
        "inference-property-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let fixture = DiskFixture::try_new_property(path).await.unwrap();
    let ([result], count) = fixture.check_property(&checker()).await.unwrap();
    assert_eq!(count, 4);
    assert!(matches!(
        result,
        SchemaFreeOutcome::NotEntailed {
            refutation: SchemaFreeRefutation::NamedPropertyMembership { .. },
            ..
        }
    ));
    fixture.assert_property_predicate(true).await.unwrap();
    let ([result], count) = fixture.check_property(&checker()).await.unwrap();
    assert_eq!(count, 5);
    assert!(matches!(result, SchemaFreeOutcome::Unsupported { .. }));
    fixture.assert_property_predicate(false).await.unwrap();
    let ([result], count) = fixture.check_property(&checker()).await.unwrap();
    assert_eq!(count, 4);
    assert!(matches!(
        result,
        SchemaFreeOutcome::NotEntailed {
            refutation: SchemaFreeRefutation::NamedPropertyMembership { .. },
            ..
        }
    ));
    fixture.remove().await.unwrap();
}
