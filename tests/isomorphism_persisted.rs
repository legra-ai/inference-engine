//! Actual separate redb epochs and indexed scratch; finite tests, not a scalability certificate.
#![cfg(feature = "cli")]
mod isomorphism_persisted_support;
use inference_engine::graph_analysis::isomorphism::IsomorphismError;
use isomorphism_persisted_support::{Case, Fault, Harness, finder};

#[tokio::test]
async fn persisted_nested_dataset_uses_one_global_bijection_and_retains_empty_graphs() {
    for case in [Case::Nested, Case::EmptyDefault] {
        let mut h = Harness::open(case, Fault::None).await.unwrap();
        assert!(
            finder()
                .dataset_isomorphic(&h.left, &h.right, &h.bridge, &mut h.scratch)
                .await
                .unwrap()
        );
        let stats = h.scratch.stats();
        assert!(stats.source_count > 2 && stats.target_count > 2);
        assert_eq!(stats.finalizations, 1);
        assert!(stats.evictions > 0);
        assert_eq!(stats.highwater, 2);
        h.close().await.unwrap();
    }
}

#[tokio::test]
async fn persisted_last_permutation_backtracks_without_losing_inverse_bindings() {
    let mut h = Harness::open(Case::LastPermutation, Fault::None)
        .await
        .unwrap();
    assert!(
        finder()
            .dataset_isomorphic(&h.left, &h.right, &h.bridge, &mut h.scratch)
            .await
            .unwrap()
    );
    assert!(h.scratch.stats().unbinds >= 3);
    assert!(h.scratch.stats().binds > h.scratch.stats().source_count);
    h.close().await.unwrap();
}

#[tokio::test]
async fn persisted_more_blanks_than_cache_keeps_fixed_resident_highwater() {
    let mut h = Harness::open(Case::Larger, Fault::None).await.unwrap();
    assert!(
        finder()
            .dataset_isomorphic(&h.left, &h.right, &h.bridge, &mut h.scratch)
            .await
            .unwrap()
    );
    let stats = h.scratch.stats();
    assert_eq!(stats.source_count, 8);
    assert_eq!(stats.target_count, 8);
    assert!(stats.evictions > stats.source_count);
    assert_eq!(stats.highwater, 2);
    assert!(stats.cleanup_commits > stats.source_count);
    h.close().await.unwrap();
}

#[tokio::test]
async fn persisted_inconsistent_shared_blank_and_empty_graph_mismatch_are_negative() {
    for case in [Case::SharedMismatch, Case::MissingEmpty] {
        let mut h = Harness::open(case, Fault::None).await.unwrap();
        assert!(
            !finder()
                .dataset_isomorphic(&h.left, &h.right, &h.bridge, &mut h.scratch)
                .await
                .unwrap()
        );
        h.close().await.unwrap();
    }
}

#[tokio::test]
async fn persisted_late_eof_io_and_cancellation_never_become_booleans() {
    for (at, fault) in [
        (1, Fault::IoAtEof(1)),
        (5, Fault::IoAtEof(5)),
        (7, Fault::IoAtEof(7)),
        (1, Fault::CancelAtEof(1)),
        (5, Fault::CancelAtEof(5)),
        (7, Fault::CancelAtEof(7)),
    ] {
        let mut h = Harness::open(Case::Nested, fault).await.unwrap();
        let error = finder()
            .dataset_isomorphic(&h.left, &h.right, &h.bridge, &mut h.scratch)
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            IsomorphismError::Target(_) | IsomorphismError::Cancelled
        ));
        assert_eq!(h.scratch.stats().finalizations, 1);
        assert!(h.right.rows_read.load(std::sync::atomic::Ordering::SeqCst) > 0);
        if at >= 5 {
            assert!(h.scratch.stats().binds >= 3);
        }
        h.close().await.unwrap();
    }
}

#[tokio::test]
async fn persisted_checked_literal_identity_keeps_lexical_language_and_direction() {
    let mut equal = Harness::open(Case::LiteralEqual, Fault::None)
        .await
        .unwrap();
    assert!(
        finder()
            .dataset_isomorphic(&equal.left, &equal.right, &equal.bridge, &mut equal.scratch)
            .await
            .unwrap()
    );
    equal.close().await.unwrap();
    for case in [
        Case::LiteralLexicalMismatch,
        Case::LiteralLanguageMismatch,
        Case::LiteralDirectionMismatch,
    ] {
        let mut h = Harness::open(case, Fault::None).await.unwrap();
        assert!(
            !finder()
                .dataset_isomorphic(&h.left, &h.right, &h.bridge, &mut h.scratch)
                .await
                .unwrap()
        );
        h.close().await.unwrap();
    }
}

#[tokio::test]
async fn persisted_identity_budget_refuses_before_native_payload_decoding() {
    let mut h = Harness::open(Case::LiteralEqual, Fault::None)
        .await
        .unwrap();
    let error = isomorphism_persisted_support::byte_limited_finder()
        .dataset_isomorphic(&h.left, &h.right, &h.bridge, &mut h.scratch)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        IsomorphismError::Identity(isomorphism_persisted_support::IdentityError::ByteLimit)
    ));
    assert_eq!(h.scratch.stats().finalizations, 1);
    h.close().await.unwrap();
}

#[tokio::test]
async fn persisted_binding_write_failure_aborts_both_indexes_and_only_finalizes() {
    let mut h = Harness::open(Case::Nested, Fault::None).await.unwrap();
    h.scratch.inject_bind_failure();
    let error = finder()
        .dataset_isomorphic(&h.left, &h.right, &h.bridge, &mut h.scratch)
        .await
        .unwrap_err();
    assert!(matches!(error, IsomorphismError::Scratch(_)));
    assert!(h.scratch.stats().rollback_verified);
    assert_eq!(h.scratch.stats().poisoned_calls, 0);
    assert_eq!(h.scratch.stats().finalizations, 1);
    h.close().await.unwrap();
}

#[tokio::test]
async fn persisted_finalize_error_suppresses_an_otherwise_positive_result() {
    let mut h = Harness::open(Case::Nested, Fault::None).await.unwrap();
    h.scratch.inject_finalize_failure();
    let error = finder()
        .dataset_isomorphic(&h.left, &h.right, &h.bridge, &mut h.scratch)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        IsomorphismError::Cleanup { prior: None, .. }
    ));
    h.close().await.unwrap();
}
