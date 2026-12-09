//! Real independent source/output indexes; finite qualification, not a scale certificate.
#![cfg(feature = "cli")]
mod set_admission_persisted_support;
use inference_engine::graph_analysis::admission::{AdmissionError, DatasetSetStore};
use set_admission_persisted_support::{Case, Fault, Harness, Term, admission};
use std::{
    future::{Future, poll_fn},
    sync::atomic::Ordering,
    task::Poll,
};

#[tokio::test]
async fn independent_persisted_declarations_deduplicate_and_reopen_exact_output() {
    let mut h = Harness::open(Case::Equal, Fault::None).await.unwrap();
    let candidate = admission().admit(&h.source, &mut h.store).await.unwrap();
    assert_eq!(h.store.stats().highwater, 2);
    assert!(h.store.stats().evictions > 2);
    assert!(h.store.stats().cache_hits > 0);
    let snapshot = h.reopen(candidate).await.unwrap();
    assert_eq!(snapshot, (4, 20, true));
    h.close().await.unwrap();
}

#[tokio::test]
async fn repeated_name_subset_foreign_and_empty_values_refuse_without_output() {
    for case in [
        Case::Subset,
        Case::Foreign,
        Case::EmptyConflict,
        Case::EmptyFirst,
        Case::Renamed,
    ] {
        let mut h = Harness::open(case, Fault::None).await.unwrap();
        assert!(matches!(
            admission().admit(&h.source, &mut h.store).await,
            Err(AdmissionError::ConflictingNamedGraph)
        ));
        assert!(h.store.stats().cleanup_commits > 1);
        assert_eq!(h.output_state().await.unwrap(), (0, 0, false));
        h.close().await.unwrap();
    }
}

#[tokio::test]
async fn late_source_failure_and_eof_cancellation_abort_indexed_candidate() {
    for fault in [Fault::GraphEof, Fault::CatalogEof, Fault::CancelEof] {
        let mut h = Harness::open(Case::Equal, fault).await.unwrap();
        let result = admission().admit(&h.source, &mut h.store).await;
        if fault == Fault::CancelEof {
            assert!(matches!(result, Err(AdmissionError::Cancelled)));
        } else {
            assert!(matches!(result, Err(AdmissionError::Source(_))));
        }
        assert_eq!(h.output_state().await.unwrap(), (0, 0, false));
        h.close().await.unwrap();
    }
}

#[tokio::test]
async fn atomic_index_failure_failed_seal_and_cancelled_seal_remain_abortable() {
    for fault in [Fault::Index, Fault::Seal, Fault::CancelSeal] {
        let mut h = Harness::open(Case::Equal, fault).await.unwrap();
        let result = admission().admit(&h.source, &mut h.store).await;
        if fault == Fault::CancelSeal {
            assert!(matches!(result, Err(AdmissionError::Cancelled)));
        } else {
            assert!(matches!(result, Err(AdmissionError::Storage(_))));
        }
        assert_eq!(h.store.stats().aborts, 1);
        assert_eq!(h.output_state().await.unwrap(), (0, 0, false));
        h.close().await.unwrap();
    }
}

#[tokio::test]
async fn reopening_checks_exact_members_not_only_matching_counts() {
    let mut h = Harness::open(Case::Equal, Fault::None).await.unwrap();
    let candidate = admission().admit(&h.source, &mut h.store).await.unwrap();
    h.corrupt_one_member().await.unwrap();
    assert!(h.reopen(candidate).await.is_err());
    h.close().await.unwrap();
}

#[tokio::test]
async fn bounded_abort_exhaustion_quarantines_a_failed_provisional_seal() {
    let mut h = Harness::open(Case::Equal, Fault::Seal).await.unwrap();
    h.store.cleanup_limit = 1;
    assert!(matches!(admission().admit(&h.source, &mut h.store).await,
                     Err(AdmissionError::Cleanup { prior, .. })
                     if matches!(*prior, AdmissionError::Storage(_))));
    let state = h.output_state().await.unwrap();
    assert!(state.0 > 0 && state.1 > 0 && state.2);
    assert!(matches!(
        admission().admit(&h.source, &mut h.store).await,
        Err(AdmissionError::Storage(_))
    ));
    h.close().await.unwrap();
}

#[tokio::test]
async fn failed_attempt_reuses_no_positive_membership_or_ordinal_marks() {
    let mut h = Harness::open(Case::Equal, Fault::CatalogEof).await.unwrap();
    assert!(admission().admit(&h.source, &mut h.store).await.is_err());
    assert_eq!(h.output_state().await.unwrap(), (0, 0, false));
    h.source.fault = Fault::None;
    let candidate = admission().admit(&h.source, &mut h.store).await.unwrap();
    assert_eq!(h.reopen(candidate).await.unwrap(), (4, 20, true));
    h.close().await.unwrap();
}

#[tokio::test]
async fn native_precommit_index_failure_rolls_back_before_abort() {
    let mut h = Harness::open(Case::Equal, Fault::Index).await.unwrap();
    h.store.begin().await.unwrap();
    let entry = h.store.entry(None).await.unwrap();
    for key in [0, 1] {
        assert!(
            h.store
                .insert(&entry.slot, &[Term(key), Term(100), Term(200)])
                .await
                .unwrap()
        );
    }
    assert!(
        h.store
            .insert(&entry.slot, &[Term(2), Term(100), Term(200)])
            .await
            .is_err()
    );
    assert_eq!(h.output_state().await.unwrap(), (1, 2, false));
    h.store.abort().await.unwrap();
    assert_eq!(h.output_state().await.unwrap(), (0, 0, false));
    h.close().await.unwrap();
}

#[tokio::test]
async fn dropping_pending_admission_requires_explicit_caller_abort() {
    let mut h = Harness::open(Case::Equal, Fault::PendingGraph)
        .await
        .unwrap();
    let paused = h.source.paused.clone();
    let controller = admission();
    let mut future = Box::pin(controller.admit(&h.source, &mut h.store));
    poll_fn(|cx| {
        assert!(future.as_mut().poll(cx).is_pending());
        if paused.load(Ordering::SeqCst) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    drop(future);
    let state = h.output_state().await.unwrap();
    assert!(state.0 > 0 && state.1 > 0 && !state.2);
    h.store.abort().await.unwrap();
    assert_eq!(h.output_state().await.unwrap(), (0, 0, false));
    h.close().await.unwrap();
}

#[tokio::test]
async fn failed_final_noop_cleanup_stays_quarantined_even_with_empty_indexes() {
    let mut baseline = Harness::open(Case::Equal, Fault::CatalogEof).await.unwrap();
    assert!(matches!(
        admission()
            .admit(&baseline.source, &mut baseline.store)
            .await,
        Err(AdmissionError::Source(_))
    ));
    let complete_cleanup = baseline.store.stats().cleanup_commits;
    assert!(complete_cleanup > 1);
    baseline.close().await.unwrap();

    let mut h = Harness::open(Case::Equal, Fault::CatalogEof).await.unwrap();
    h.store.cleanup_limit = complete_cleanup - 1;
    assert!(matches!(admission().admit(&h.source, &mut h.store).await,
                     Err(AdmissionError::Cleanup { prior, .. })
                     if matches!(*prior, AdmissionError::Source(_))));
    assert_eq!(h.output_state().await.unwrap(), (0, 0, false));
    h.source.fault = Fault::None;
    assert!(matches!(
        admission().admit(&h.source, &mut h.store).await,
        Err(AdmissionError::Storage(_))
    ));
    h.store.cleanup_limit = 128;
    h.store.abort().await.unwrap();
    let candidate = admission().admit(&h.source, &mut h.store).await.unwrap();
    assert_eq!(h.reopen(candidate).await.unwrap(), (4, 20, true));
    h.close().await.unwrap();
}
