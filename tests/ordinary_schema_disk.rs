//! Actual persisted tuple storage, stable IDs, frozen epochs and fresh scratch.
#![cfg(feature = "oxigraph-disk-tests")]
mod schema_disk_support;
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12FragmentError, Rdfs12FragmentLimits, Rdfs12SchemaEntailment,
        Rdfs12SchemaOutcome, Rdfs12SchemaRefutation,
    },
    reasoning::{OccurrenceLimits, RunLimits},
};
use schema_disk_support::Case;
use std::{
    num::{NonZeroU32, NonZeroU64},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::fs;
fn checker() -> Rdfs12SchemaEntailment {
    let u = |n| NonZeroU32::new(n).unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            OccurrenceLimits::new(u(16), n(1000), n(10000)),
            EntailmentLimits::new(u(32), u(32), u(128), n(100000)),
            u(4096),
        ),
        RunLimits::new(u(32), n(256), n(100000)),
    )
}
fn path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "inference-schema-{name}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}

#[tokio::test]
async fn persisted_subclass_probes_use_completed_selected_closure_after_bridge_insert_and_delete() {
    let path = path("subclass");
    let case = Case::subclass();
    assert_ne!(case.bridge, case.goal);
    schema_disk_support::prepare(&path, &case).await.unwrap();
    // A complete bridge exists in a foreign graph throughout all three attempts.
    let first = schema_disk_support::run(&path, Case::subclass(), &checker(), 1, false, false)
        .await
        .unwrap();
    assert_eq!(first.source_rows, 3);
    assert!(!first.goal_in_closure);
    assert!(matches!(
        first.outcome.unwrap(),
        Rdfs12SchemaOutcome::NotEntailed {
            refutation: Rdfs12SchemaRefutation::AbsentSubclassPath { .. },
            ..
        }
    ));
    schema_disk_support::bridge(&path, case.bridge, true)
        .await
        .unwrap();
    let second = schema_disk_support::run(&path, Case::subclass(), &checker(), 2, false, false)
        .await
        .unwrap();
    assert_eq!(second.source_rows, 4);
    assert!(second.goal_in_closure);
    assert!(matches!(
        second.outcome.unwrap(),
        Rdfs12SchemaOutcome::Unsupported { .. }
    ));
    schema_disk_support::bridge(&path, case.bridge, false)
        .await
        .unwrap();
    let third = schema_disk_support::run(&path, Case::subclass(), &checker(), 3, false, false)
        .await
        .unwrap();
    assert_eq!(third.source_rows, 3);
    assert!(!third.goal_in_closure);
    assert!(matches!(
        third.outcome.unwrap(),
        Rdfs12SchemaOutcome::NotEntailed {
            refutation: Rdfs12SchemaRefutation::AbsentSubclassPath { .. },
            ..
        }
    ));
    fs::remove_dir_all(path).await.unwrap();
}

#[tokio::test]
async fn persisted_numbered_membership_is_refuted_only_while_selected_source_admission_holds() {
    let path = path("membership");
    let case = Case::membership();
    schema_disk_support::prepare(&path, &case).await.unwrap();
    // The foreign graph contains the exact target, but the selected source has only member.
    let first = schema_disk_support::run(&path, Case::membership(), &checker(), 1, false, false)
        .await
        .unwrap();
    assert_eq!(first.source_rows, 1);
    assert!(matches!(
        first.outcome.unwrap(),
        Rdfs12SchemaOutcome::NotEntailed {
            refutation: Rdfs12SchemaRefutation::EmptyContainerProperty { .. },
            ..
        }
    ));
    schema_disk_support::bridge(&path, case.bridge, true)
        .await
        .unwrap();
    let second = schema_disk_support::run(&path, Case::membership(), &checker(), 2, false, false)
        .await
        .unwrap();
    assert_eq!(second.source_rows, 2);
    assert!(matches!(
        second.outcome.unwrap(),
        Rdfs12SchemaOutcome::Unsupported {
            restriction:
                inference_engine::entailment::Rdfs12FragmentRestriction::UnsupportedSourceSchema,
            ..
        }
    ));
    schema_disk_support::bridge(&path, case.bridge, false)
        .await
        .unwrap();
    let third = schema_disk_support::run(&path, Case::membership(), &checker(), 3, false, false)
        .await
        .unwrap();
    assert_eq!(third.source_rows, 1);
    assert!(matches!(
        third.outcome.unwrap(),
        Rdfs12SchemaOutcome::NotEntailed {
            refutation: Rdfs12SchemaRefutation::EmptyContainerProperty { .. },
            ..
        }
    ));
    fs::remove_dir_all(path).await.unwrap();
}

#[tokio::test]
async fn persisted_declaration_probes_reopen_and_only_selected_insertions_remove_the_countermodel()
{
    for relation in ["domain", "range"] {
        let path = path(relation);
        let case = Case::declaration(relation);
        schema_disk_support::prepare(&path, &case).await.unwrap();
        // prepare also inserts the exact target declaration into a foreign graph.
        let first = schema_disk_support::run(
            &path,
            Case::declaration(relation),
            &checker(),
            1,
            false,
            false,
        )
        .await
        .unwrap();
        assert_eq!(first.source_rows, 5);
        assert!(matches!(
            first.outcome.unwrap(),
            Rdfs12SchemaOutcome::NotEntailed {
                refutation: Rdfs12SchemaRefutation::AbsentDeclaration { .. },
                ..
            }
        ));
        schema_disk_support::bridge(&path, case.bridge, true)
            .await
            .unwrap();
        let second = schema_disk_support::run(
            &path,
            Case::declaration(relation),
            &checker(),
            2,
            false,
            false,
        )
        .await
        .unwrap();
        assert_eq!(second.source_rows, 6);
        assert!(matches!(
            second.outcome.unwrap(),
            Rdfs12SchemaOutcome::Unsupported { .. }
        ));
        schema_disk_support::bridge(&path, case.bridge, false)
            .await
            .unwrap();
        let third = schema_disk_support::run(
            &path,
            Case::declaration(relation),
            &checker(),
            3,
            false,
            false,
        )
        .await
        .unwrap();
        assert_eq!(third.source_rows, 5);
        assert!(matches!(
            third.outcome.unwrap(),
            Rdfs12SchemaOutcome::NotEntailed {
                refutation: Rdfs12SchemaRefutation::AbsentDeclaration { .. },
                ..
            }
        ));
        fs::remove_dir_all(path).await.unwrap();
    }
}

#[tokio::test]
async fn persisted_selected_schema_reopens_and_deletion_invalidates_without_foreign_leakage() {
    let path = path("deletion");
    let case = Case::new();
    schema_disk_support::prepare(&path, &case).await.unwrap();
    let first = schema_disk_support::run(&path, Case::new(), &checker(), 1, false, false)
        .await
        .unwrap();
    assert!(matches!(
        first.outcome.unwrap(),
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
    assert_eq!(first.source_rows, 6);
    schema_disk_support::bridge(&path, case.bridge, true)
        .await
        .unwrap();
    let second = schema_disk_support::run(&path, Case::new(), &checker(), 2, false, false)
        .await
        .unwrap();
    assert!(matches!(
        second.outcome.unwrap(),
        Rdfs12SchemaOutcome::Entailed(_)
    ));
    assert_eq!(second.source_rows, 7);
    schema_disk_support::bridge(&path, case.bridge, false)
        .await
        .unwrap();
    let third = schema_disk_support::run(&path, Case::new(), &checker(), 3, false, false)
        .await
        .unwrap();
    assert!(matches!(
        third.outcome.unwrap(),
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
    assert_eq!(third.source_rows, 6);
    fs::remove_dir_all(path).await.unwrap();
}
#[tokio::test]
async fn frozen_source_and_target_do_not_change_when_their_original_graphs_change() {
    let path = path("snapshots");
    schema_disk_support::prepare(&path, &Case::new())
        .await
        .unwrap();
    let result = schema_disk_support::run(&path, Case::new(), &checker(), 1, false, true)
        .await
        .unwrap();
    assert!(matches!(
        result.outcome.unwrap(),
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
    assert_eq!(result.source_rows, 7);
    fs::remove_dir_all(path).await.unwrap();
}
#[tokio::test]
async fn generalized_scratch_and_nested_blank_identity_use_the_same_persisted_key_domain() {
    let path = path("nested");
    schema_disk_support::prepare(&path, &Case::nested().await)
        .await
        .unwrap();
    let result = schema_disk_support::run(&path, Case::nested().await, &checker(), 1, false, false)
        .await
        .unwrap();
    assert!(matches!(
        result.outcome.unwrap(),
        Rdfs12SchemaOutcome::Entailed(_)
    ));
    assert!(result.generalized_scratch);
    assert_eq!(result.source_rows, 7);
    fs::remove_dir_all(path).await.unwrap();
}
#[tokio::test]
async fn a_foreign_property_bridge_in_scratch_fails_initial_identity_validation() {
    let path = path("foreign-scratch");
    schema_disk_support::prepare(&path, &Case::new())
        .await
        .unwrap();
    let result = schema_disk_support::run(&path, Case::new(), &checker(), 1, true, false)
        .await
        .unwrap();
    assert!(matches!(
        result.outcome,
        Err(Rdfs12FragmentError::InitialState { .. })
    ));
    assert_eq!(result.source_rows, 6);
    fs::remove_dir_all(path).await.unwrap();
}

#[tokio::test]
async fn persisted_descriptions_do_not_copy_properties_and_actual_assertions_invalidate_the_negative()
 {
    let path = path("reification");
    let case = Case::reification();
    schema_disk_support::prepare(&path, &case).await.unwrap();
    // prepare places the exact target assertion in a foreign graph, outside the selected source.
    let before = schema_disk_support::run(&path, Case::reification(), &checker(), 1, false, false)
        .await
        .unwrap();
    assert!(matches!(
        before.outcome.unwrap(),
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
    assert_eq!(before.source_rows, 9);
    schema_disk_support::bridge(&path, case.bridge, true)
        .await
        .unwrap();
    let inserted =
        schema_disk_support::run(&path, Case::reification(), &checker(), 2, false, false)
            .await
            .unwrap();
    assert!(matches!(
        inserted.outcome.unwrap(),
        Rdfs12SchemaOutcome::Entailed(_)
    ));
    assert_eq!(inserted.source_rows, 10);
    schema_disk_support::bridge(&path, case.bridge, false)
        .await
        .unwrap();
    let deleted = schema_disk_support::run(&path, Case::reification(), &checker(), 3, false, false)
        .await
        .unwrap();
    assert!(matches!(
        deleted.outcome.unwrap(),
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
    assert_eq!(deleted.source_rows, 9);
    fs::remove_dir_all(path).await.unwrap();
}
