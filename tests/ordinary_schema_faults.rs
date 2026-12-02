//! Cancellation and late read faults cannot become schema entailment decisions.
mod schema_fault_support;
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentError, EntailmentLimits, Rdfs12FragmentError, Rdfs12FragmentLimits,
        Rdfs12SchemaEntailment,
    },
    reasoning::{OccurrenceLimits, ReasoningError, ReasoningStore},
};
use schema_fault_support::{Graph, Store};
use source_support::{Fixture, MemoryStore};
use std::{
    num::{NonZeroU32, NonZeroU64},
    sync::atomic::Ordering,
};
fn checker() -> Rdfs12SchemaEntailment {
    let u = |n| NonZeroU32::new(n).unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            OccurrenceLimits::new(u(16), n(1000), n(10000)),
            EntailmentLimits::new(u(16), u(16), u(64), n(100000)),
            u(4096),
        ),
        source_support::context_config().target.structural,
    )
}
async fn target(row: [u64; 3]) -> <MemoryStore as ReasoningStore>::Snapshot {
    MemoryStore::new([row]).snapshot().await.unwrap()
}
fn fixture() -> (Fixture, [u64; 3]) {
    let mut f = Fixture::new();
    let a = f.iri("urn:fault:a");
    let p = f.iri("urn:fault:p");
    let b = f.iri("urn:fault:b");
    f.store.inner.asserted.insert([a, p, b]);
    (f, [a, p, b])
}
#[tokio::test]
async fn backend_cancellation_at_entry_does_not_open_either_input() {
    let (mut f, row) = fixture();
    let source = Graph::new(f.store.snapshot().await.unwrap(), 0, false, None);
    let target = Graph::new(target(row).await, 0, false, None);
    let mut scratch = Store::new(f.store);
    scratch.backend_cancel.store(true, Ordering::Relaxed);
    assert!(matches!(
        checker()
            .run(&source, &mut scratch, &target, &f.access)
            .await,
        Err(Rdfs12FragmentError::Cancelled)
    ));
    assert_eq!(source.scans.load(Ordering::Relaxed), 0);
    assert_eq!(target.scans.load(Ordering::Relaxed), 0);
}
#[tokio::test]
async fn backend_cancellation_after_source_eof_does_not_open_the_target() {
    let (mut f, row) = fixture();
    let initial = f.store.snapshot().await.unwrap();
    let mut scratch = Store::new(f.store);
    let source = Graph::new(initial, 1, false, Some(scratch.backend_cancel.clone()));
    let target = Graph::new(target(row).await, 0, false, None);
    assert!(matches!(
        checker()
            .run(&source, &mut scratch, &target, &f.access)
            .await,
        Err(Rdfs12FragmentError::Cancelled)
    ));
    assert_eq!(target.scans.load(Ordering::Relaxed), 0);
    assert!(scratch.inner.inner.inferred.is_empty());
}
#[tokio::test]
async fn cancellation_from_either_domain_during_core_stops_after_the_first_write() {
    for access_cancel in [false, true] {
        let (mut f, row) = fixture();
        let source = f.store.snapshot().await.unwrap();
        let access_flag = f.store.inner.cancel_signal.as_ref().unwrap().clone();
        let mut scratch = Store::new(f.store);
        scratch.cancel_after_write = Some(if access_cancel {
            access_flag
        } else {
            scratch.backend_cancel.clone()
        });
        assert!(matches!(
            checker()
                .run(&source, &mut scratch, &target(row).await, &f.access)
                .await,
            Err(Rdfs12FragmentError::Core(ReasoningError::Cancelled))
        ));
        assert_eq!(scratch.inner.inner.inferred.len(), 1);
    }
}
#[tokio::test]
async fn late_target_eof_failure_after_full_admission_and_core_is_an_error() {
    let (mut f, row) = fixture();
    let source = f.store.snapshot().await.unwrap();
    let target = Graph::new(target(row).await, 2, true, None);
    assert!(matches!(
        checker()
            .run(&source, &mut f.store, &target, &f.access)
            .await,
        Err(Rdfs12FragmentError::Search(EntailmentError::Storage(_)))
    ));
    assert!(!f.store.inner.inferred.is_empty());
}
#[tokio::test]
async fn cancellation_at_the_final_target_eof_invalidates_a_pending_match() {
    let (mut f, row) = fixture();
    let source = f.store.snapshot().await.unwrap();
    let target = Graph::new(
        target(row).await,
        2,
        false,
        Some(f.store.inner.cancel_signal.as_ref().unwrap().clone()),
    );
    assert!(matches!(
        checker()
            .run(&source, &mut f.store, &target, &f.access)
            .await,
        Err(Rdfs12FragmentError::Search(EntailmentError::Cancelled))
            | Err(Rdfs12FragmentError::Cancelled)
    ));
}
#[tokio::test]
async fn final_snapshot_failure_after_an_empty_completed_core_is_not_non_entailment() {
    let mut f = Fixture::new();
    let a = f.iri("urn:fault:a");
    let p = f.iri("urn:fault:p");
    let b = f.iri("urn:fault:b");
    let source = f.store.snapshot().await.unwrap();
    let mut scratch = Store::new(f.store);
    // Empty core has one immutable round, between the identity and final snapshots.
    scratch.fail_snapshot = Some(3);
    assert!(matches!(
        checker()
            .run(&source, &mut scratch, &target([a, p, b]).await, &f.access)
            .await,
        Err(Rdfs12FragmentError::Graph { .. })
    ));
}
