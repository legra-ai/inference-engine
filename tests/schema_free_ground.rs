//! A negative verdict requires completed admission and a fragment countermodel.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, SchemaFreeGroundEntailment, SchemaFreeGroundLimits,
        SchemaFreeGroundOutcome, SchemaFreeGroundRestriction,
    },
    reasoning::{LiteralRole, OccurrenceLimits, ReasoningStore, TermPosition as P},
};
use source_support::{Fixture, MemoryStore};
use std::num::{NonZeroU32, NonZeroU64};
fn n(value: u64) -> NonZeroU64 {
    NonZeroU64::new(value).unwrap()
}
fn u(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).unwrap()
}
fn limits() -> SchemaFreeGroundLimits {
    SchemaFreeGroundLimits::new(
        OccurrenceLimits::new(u(16), n(1000), n(10000)),
        EntailmentLimits::new(u(16), u(16), u(64), n(10000)),
        u(4096),
    )
}
async fn target(
    rows: impl IntoIterator<Item = [u64; 3]>,
) -> <MemoryStore as ReasoningStore>::Snapshot {
    MemoryStore::new(rows).snapshot().await.unwrap()
}
#[tokio::test]
async fn quoted_contents_have_a_negative_rdfs_decision_but_the_asserted_quote_is_positive() {
    let mut f = Fixture::new();
    let s = f.iri("urn:ordinary:s");
    let claims = f.iri("urn:ordinary:claims");
    let a = f.iri("urn:ordinary:a");
    let p = f.iri("urn:ordinary:p");
    let b = f.iri("urn:ordinary:b");
    let quote = f.quoted([a, p, b]).await;
    f.store.inner.asserted.insert([s, claims, quote]);
    let source = f.store.snapshot().await.unwrap();
    let checker = SchemaFreeGroundEntailment::new(limits());
    let result = checker
        .check(&source, &target([[a, p, b]]).await, &f.access)
        .await
        .unwrap();
    let SchemaFreeGroundOutcome::NotEntailed(report) = result else {
        panic!("missing countermodel decision");
    };
    assert_eq!(report.source_occurrences, 6);
    assert_eq!(report.target_occurrences, 3);
    assert_eq!(report.target_triples, 1);
    assert!(matches!(
        checker
            .check(&source, &target([[s, claims, quote]]).await, &f.access)
            .await
            .unwrap(),
        SchemaFreeGroundOutcome::Entailed(_)
    ));
    assert!(f.store.inner.inferred.is_empty());
}
#[tokio::test]
async fn a_source_existential_does_not_force_a_fixed_target_name() {
    let mut f = Fixture::new();
    let blank = f.blank(0, "source").unwrap();
    let a = f.iri("urn:ordinary:a");
    let p = f.iri("urn:ordinary:p");
    let b = f.iri("urn:ordinary:b");
    f.store.inner.asserted.insert([blank, p, b]);
    let source = f.store.snapshot().await.unwrap();
    let checker = SchemaFreeGroundEntailment::new(limits());
    assert!(matches!(
        checker
            .check(&source, &target([[a, p, b]]).await, &f.access)
            .await
            .unwrap(),
        SchemaFreeGroundOutcome::NotEntailed(_)
    ));
    assert!(matches!(
        checker
            .check(&source, &target([[blank, p, b]]).await, &f.access)
            .await
            .unwrap(),
        SchemaFreeGroundOutcome::Unsupported { .. }
    ));
    assert!(matches!(
        checker
            .check(&source, &target([]).await, &f.access)
            .await
            .unwrap(),
        SchemaFreeGroundOutcome::Entailed(_)
    ));
}
#[tokio::test]
async fn a_nested_target_blank_is_unsupported_with_its_exact_target_path() {
    let mut f = Fixture::new();
    let s = f.iri("urn:ordinary:s");
    let p = f.iri("urn:ordinary:p");
    let b = f.iri("urn:ordinary:b");
    let blank = f.blank(1, "nested-target").unwrap();
    let inner = f.quoted([blank, p, b]).await;
    let outer = f.quoted([s, p, inner]).await;
    let root = [s, p, outer];
    let source = f.store.snapshot().await.unwrap();
    let result = SchemaFreeGroundEntailment::new(limits())
        .check(&source, &target([root]).await, &f.access)
        .await
        .unwrap();
    let SchemaFreeGroundOutcome::Unsupported {
        restriction,
        occurrence,
    } = result
    else {
        panic!("a nested target existential must remain outside this fragment");
    };
    assert_eq!(restriction, SchemaFreeGroundRestriction::TargetBlank);
    assert_eq!(occurrence.role, LiteralRole::TargetContext);
    assert_eq!(occurrence.root, root);
    assert_eq!(occurrence.parent, [blank, p, b]);
    assert_eq!(occurrence.term, blank);
    assert_eq!(
        occurrence.path.positions().copied().collect::<Vec<_>>(),
        [P::Object, P::Object, P::Subject]
    );
}
#[tokio::test]
async fn reserved_vocabulary_inside_nested_quotes_is_rejected_in_either_graph() {
    for reserved in [
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#Property",
        "http://www.w3.org/2000/01/rdf-schema#Resource",
        "http://www.w3.org/2001/XMLSchema#string",
    ] {
        for in_source in [true, false] {
            let mut f = Fixture::new();
            let a = f.iri("urn:ordinary:a");
            let p = f.iri("urn:ordinary:p");
            let term = f.iri(reserved);
            let inner = f.quoted([a, p, term]).await;
            let outer = f.quoted([a, p, inner]).await;
            let root = [a, p, outer];
            if in_source {
                f.store.inner.asserted.insert(root);
            }
            let source = f.store.snapshot().await.unwrap();
            let goal = target(if in_source { Vec::new() } else { vec![root] }).await;
            let result = SchemaFreeGroundEntailment::new(limits())
                .check(&source, &goal, &f.access)
                .await
                .unwrap();
            let SchemaFreeGroundOutcome::Unsupported {
                restriction,
                occurrence,
            } = result
            else {
                panic!("recursive standard vocabulary must fail admission");
            };
            assert_eq!(restriction, SchemaFreeGroundRestriction::ReservedVocabulary);
            assert_eq!(
                occurrence.role,
                if in_source {
                    LiteralRole::Source
                } else {
                    LiteralRole::TargetContext
                }
            );
            assert_eq!(occurrence.root, root);
            assert_eq!(occurrence.parent, [a, p, term]);
            assert_eq!(occurrence.term, term);
            assert_eq!(
                occurrence.path.positions().copied().collect::<Vec<_>>(),
                [P::Object, P::Object, P::Object]
            );
        }
    }
}
#[tokio::test]
async fn a_nested_source_existential_does_not_force_the_ground_target_quote() {
    for source_blank in [true, false] {
        let mut f = Fixture::new();
        let a = f.iri("urn:ordinary:a");
        let p = f.iri("urn:ordinary:p");
        let b = f.iri("urn:ordinary:b");
        let source_term = if source_blank {
            f.blank(0, "nested-source").unwrap()
        } else {
            a
        };
        let source_inner = f.quoted([source_term, p, b]).await;
        let source_outer = f.quoted([a, p, source_inner]).await;
        f.store.inner.asserted.insert([a, p, source_outer]);
        let target_inner = f.quoted([a, p, b]).await;
        let target_outer = f.quoted([a, p, target_inner]).await;
        let source = f.store.snapshot().await.unwrap();
        let result = SchemaFreeGroundEntailment::new(limits())
            .check(&source, &target([[a, p, target_outer]]).await, &f.access)
            .await
            .unwrap();
        if source_blank {
            assert!(matches!(result, SchemaFreeGroundOutcome::NotEntailed(_)));
        } else {
            assert!(matches!(result, SchemaFreeGroundOutcome::Entailed(_)));
        }
    }
}
#[tokio::test]
async fn schema_literals_and_generalized_positions_never_receive_negative_certificates() {
    for excluded in 0..3 {
        let mut f = Fixture::new();
        let a = f.iri("urn:ordinary:a");
        let p = f.iri("urn:ordinary:p");
        let b = f.iri("urn:ordinary:b");
        let source_row = match excluded {
            0 => [
                a,
                f.iri("http://www.w3.org/2000/01/rdf-schema#subClassOf"),
                b,
            ],
            1 => [a, p, f.literal("bad\0string")],
            _ => [f.quoted([a, p, b]).await, p, b],
        };
        f.store.inner.asserted.insert(source_row);
        let source = f.store.snapshot().await.unwrap();
        assert!(matches!(
            SchemaFreeGroundEntailment::new(limits())
                .check(&source, &target([[a, p, b]]).await, &f.access)
                .await
                .unwrap(),
            SchemaFreeGroundOutcome::Unsupported { .. }
        ));
    }
}
#[tokio::test]
async fn late_source_or_target_cursor_failure_cannot_become_a_negative_decision() {
    for source_failure in [true, false] {
        let mut f = Fixture::new();
        let a = f.iri("urn:ordinary:a");
        let p = f.iri("urn:ordinary:p");
        let b = f.iri("urn:ordinary:b");
        f.store.inner.asserted.insert([b, p, a]);
        f.store.inner.fail_cursor = source_failure;
        let source = f.store.snapshot().await.unwrap();
        let mut target_store = MemoryStore::new([[a, p, b]]);
        target_store.fail_cursor = !source_failure;
        let goal = target_store.snapshot().await.unwrap();
        assert!(
            SchemaFreeGroundEntailment::new(limits())
                .check(&source, &goal, &f.access)
                .await
                .is_err()
        );
    }
}
#[tokio::test]
async fn cancellation_and_traversal_iri_or_matching_limits_are_errors() {
    for failure in 0..4 {
        let mut f = Fixture::new();
        let a = f.iri("urn:ordinary:a");
        let p = f.iri("urn:ordinary:p");
        let b = f.iri("urn:ordinary:b");
        let source = f.store.snapshot().await.unwrap();
        let config = match failure {
            0 => {
                f.cancel();
                limits()
            }
            1 => SchemaFreeGroundLimits::new(
                OccurrenceLimits::new(u(16), n(2), n(10000)),
                EntailmentLimits::new(u(16), u(16), u(64), n(10000)),
                u(4096),
            ),
            2 => SchemaFreeGroundLimits::new(
                OccurrenceLimits::new(u(16), n(1000), n(10000)),
                EntailmentLimits::new(u(16), u(16), u(64), n(10000)),
                u(1),
            ),
            _ => SchemaFreeGroundLimits::new(
                OccurrenceLimits::new(u(16), n(1000), n(10000)),
                EntailmentLimits::new(u(16), u(16), u(64), n(1)),
                u(4096),
            ),
        };
        assert!(
            SchemaFreeGroundEntailment::new(config)
                .check(&source, &target([[a, p, b]]).await, &f.access)
                .await
                .is_err()
        );
    }
}
