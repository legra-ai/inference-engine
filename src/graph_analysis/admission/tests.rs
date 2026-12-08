//! Bounded semantic fixtures; native storage qualification is separate.
mod fixture;
use super::*;
use fixture::{Input, Store};
use std::{future::Future, num::NonZeroU64};
fn run(future: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future);
}
fn limits() -> AdmissionLimits {
    AdmissionLimits::new(NonZeroU64::new(10000).unwrap())
}
/// Requirement RDF11-GRAPH-SET: <https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#section-rdf-graph>
/// Requirement RDF12-GRAPH-SET: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-rdf-graph>
#[test]
fn graph_membership_is_a_set_without_collapsing_distinct_exact_terms() {
    run(async {
        let source = Input::new(&[[1, 2, 3], [1, 2, 3], [1, 2, 4]], &[]);
        let mut store = Store::new();
        let candidate = DatasetAdmission::new(limits())
            .admit(&source, &mut store)
            .await
            .unwrap();
        assert_eq!(candidate, 1);
        assert_eq!(store.graphs[0].triples.len(), 2);
    });
}
/// Requirement RDF11-DATASET-UNIQUE-NAMES: <https://www.w3.org/TR/2014/REC-rdf11-concepts-20140225/#section-dataset>
/// Requirement RDF12-DATASET-UNIQUE-NAMES: <https://www.w3.org/TR/2026/CRD-rdf12-concepts-20261116/#section-dataset>
#[test]
fn repeated_names_require_exact_set_equality_and_preserve_empty_graphs() {
    run(async {
        let source = Input::new(
            &[],
            &[
                (7, &[[1, 2, 3], [1, 2, 4]]),
                (7, &[[1, 2, 4], [1, 2, 3], [1, 2, 4]]),
                (8, &[]),
                (8, &[]),
            ],
        );
        let mut store = Store::new();
        DatasetAdmission::new(limits())
            .admit(&source, &mut store)
            .await
            .unwrap();
        assert_eq!(store.graphs.len(), 3);
        assert_eq!(store.graphs[2].triples.len(), 0);
        for rows in [&[[1, 2, 3]][..], &[[1, 2, 3], [1, 2, 5]][..], &[][..]] {
            let source = Input::new(&[], &[(7, &[[1, 2, 3], [1, 2, 4]]), (7, rows)]);
            let mut store = Store::new();
            assert!(matches!(
                DatasetAdmission::new(limits())
                    .admit(&source, &mut store)
                    .await,
                Err(AdmissionError::ConflictingNamedGraph)
            ));
            assert!(store.aborted);
            assert!(!store.sealed);
        }
    });
}
#[tokio::test]
async fn late_catalog_error_suppresses_conflict_and_aborts() {
    let mut source = Input::new(&[], &[(7, &[]), (7, &[[1, 2, 3]])]);
    source.fail_eof = true;
    let mut store = Store::new();
    assert!(matches!(
        DatasetAdmission::new(limits())
            .admit(&source, &mut store)
            .await,
        Err(AdmissionError::Source(_))
    ));
    assert!(store.aborted);
}
#[tokio::test]
async fn budget_cancellation_and_seal_errors_never_publish_partial_candidates() {
    let source = Input::new(&[[1, 2, 3]], &[]);
    for work in 1..20 {
        let mut store = Store::new();
        let result = DatasetAdmission::new(AdmissionLimits::new(NonZeroU64::new(work).unwrap()))
            .admit(&source, &mut store)
            .await;
        if result.is_err() {
            assert!(!store.sealed);
            assert!(store.aborted || !store.begun);
        }
    }
    let mut store = Store::new();
    store.fail_seal = true;
    assert!(matches!(
        DatasetAdmission::new(limits())
            .admit(&source, &mut store)
            .await,
        Err(AdmissionError::Storage(_))
    ));
    assert!(store.aborted);
    let mut store = Store::new();
    store.fail_seal = true;
    store.fail_abort = true;
    assert!(matches!(
        DatasetAdmission::new(limits())
            .admit(&source, &mut store)
            .await,
        Err(AdmissionError::Cleanup { .. })
    ));
    let mut source = source;
    source.cancel_eof = true;
    let mut store = Store::new();
    assert!(matches!(
        DatasetAdmission::new(limits())
            .admit(&source, &mut store)
            .await,
        Err(AdmissionError::Cancelled)
    ));
    assert!(store.aborted);
}

#[tokio::test]
async fn every_storage_failure_aborts_without_using_poisoned_state() {
    let input = Input::new(
        &[[1, 2, 3]],
        &[(7, &[[1, 2, 4]]), (7, &[[1, 2, 4], [1, 2, 4]])],
    );
    let mut complete = Store::new();
    DatasetAdmission::new(limits())
        .admit(&input, &mut complete)
        .await
        .unwrap();
    for failure in 1..=complete.calls {
        let mut store = Store::new();
        store.fail_at = failure;
        assert!(matches!(
            DatasetAdmission::new(limits())
                .admit(&input, &mut store)
                .await,
            Err(AdmissionError::Storage(_))
        ));
        assert!(!store.sealed);
        assert!(store.aborted || !store.begun);
    }
}
#[tokio::test]
async fn late_triple_eof_errors_do_not_become_successful_sets() {
    let mut input = Input::new(&[[1, 2, 3], [1, 2, 3]], &[]);
    input.fail_default_eof();
    let mut store = Store::new();
    assert!(matches!(
        DatasetAdmission::new(limits())
            .admit(&input, &mut store)
            .await,
        Err(AdmissionError::Source(_))
    ));
    assert!(store.aborted);
}
#[tokio::test]
async fn ordinal_overflow_refuses_before_reusing_an_epoch_mark() {
    let input = Input::new(&[], &[]);
    let mut store = Store::new();
    store.begin().await.unwrap();
    let mut context = super::run::Context {
        input: &input,
        store: &mut store,
        remaining: 100,
        used: 0,
        ordinal: u64::MAX,
        conflict: false,
    };
    assert!(matches!(
        context.run().await,
        Err(AdmissionError::CounterOverflow)
    ));
    context.store.abort().await.unwrap();
}

#[tokio::test]
async fn names_do_not_merge_graphs_or_reuse_membership_marks() {
    let input = Input::new(
        &[[1, 2, 3]],
        &[
            (7, &[[1, 2, 3], [1, 2, 4]]),
            (8, &[[1, 2, 3], [1, 2, 4]]),
            (7, &[[1, 2, 4], [1, 2, 3]]),
        ],
    );
    let mut store = Store::new();
    DatasetAdmission::new(limits())
        .admit(&input, &mut store)
        .await
        .unwrap();
    assert_eq!(store.graphs.len(), 3);
    let input = Input::new(
        &[],
        &[
            (7, &[[1, 2, 3], [1, 2, 4]]),
            (7, &[[1, 2, 4], [1, 2, 3]]),
            (7, &[[1, 2, 3]]),
        ],
    );
    let mut store = Store::new();
    assert!(matches!(
        DatasetAdmission::new(limits())
            .admit(&input, &mut store)
            .await,
        Err(AdmissionError::ConflictingNamedGraph)
    ));
}
#[tokio::test]
async fn cancellation_during_sealing_invalidates_the_provisional_candidate() {
    let input = Input::new(&[], &[]);
    let mut store = Store::new();
    store.cancel_on_seal = Some(input.cancellation_flag());
    assert!(matches!(
        DatasetAdmission::new(limits())
            .admit(&input, &mut store)
            .await,
        Err(AdmissionError::Cancelled)
    ));
    assert!(store.aborted);
    assert!(!store.sealed);
}
