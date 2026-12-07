//! Ordinary-schema decisions require a complete core closure and fresh isolated scratch.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentError, EntailmentLimits, Rdfs12FragmentEntailment, Rdfs12FragmentError,
        Rdfs12FragmentLimits, Rdfs12FragmentOutcome, Rdfs12FragmentRestriction,
        Rdfs12SchemaEntailment, Rdfs12SchemaOutcome,
    },
    reasoning::{Limit, OccurrenceLimits, ReasoningError, ReasoningStore, RunLimits},
};
use source_support::{Fixture, MemoryStore};
use std::num::{NonZeroU32, NonZeroU64};

fn u(n: u32) -> NonZeroU32 {
    NonZeroU32::new(n).unwrap()
}
fn n(n: u64) -> NonZeroU64 {
    NonZeroU64::new(n).unwrap()
}
fn limits(steps: u64) -> Rdfs12FragmentLimits {
    Rdfs12FragmentLimits::new(
        OccurrenceLimits::new(u(16), n(1000), n(10000)),
        EntailmentLimits::new(u(32), u(32), u(128), n(steps)),
        u(4096),
    )
}
fn core(rounds: u32) -> RunLimits {
    RunLimits::new(u(rounds), n(3000), n(1_000_000))
}
fn checker() -> Rdfs12SchemaEntailment {
    Rdfs12SchemaEntailment::new(limits(100000), core(32))
}
async fn target(
    rows: impl IntoIterator<Item = [u64; 3]>,
) -> <MemoryStore as ReasoningStore>::Snapshot {
    MemoryStore::new(rows).snapshot().await.unwrap()
}
struct Schema {
    fixture: Fixture,
    a: u64,
    b: u64,
    p: u64,
    q: u64,
    r: u64,
    class: u64,
    subproperty: u64,
}
impl Schema {
    fn new(bridge: bool) -> Self {
        let mut fixture = Fixture::new();
        let a = fixture.iri("urn:schema:a");
        let b = fixture.iri("urn:schema:b");
        let p = fixture.iri("urn:schema:p");
        let q = fixture.iri("urn:schema:q");
        let r = fixture.iri("urn:schema:r");
        let class = fixture.iri("urn:schema:C");
        let super_class = fixture.iri("urn:schema:D");
        let subproperty = fixture.iri("http://www.w3.org/2000/01/rdf-schema#subPropertyOf");
        let domain = fixture.iri("http://www.w3.org/2000/01/rdf-schema#domain");
        let range = fixture.iri("http://www.w3.org/2000/01/rdf-schema#range");
        fixture.store.inner.asserted.extend([
            [a, p, b],
            [p, subproperty, q],
            [q, domain, class],
            [q, range, super_class],
            [r, domain, class],
            [class, 2, super_class],
        ]);
        if bridge {
            fixture.store.inner.asserted.insert([q, subproperty, r]);
        }
        Self {
            fixture,
            a,
            b,
            p,
            q,
            r,
            class,
            subproperty,
        }
    }
}

#[tokio::test]
async fn domain_does_not_reverse_into_data_but_a_subproperty_bridge_does() {
    for bridge in [false, true] {
        let mut f = Schema::new(bridge);
        let source = f.fixture.store.snapshot().await.unwrap();
        let target = target([[f.a, f.r, f.b]]).await;
        let result = checker()
            .run(&source, &mut f.fixture.store, &target, &f.fixture.access)
            .await
            .unwrap();
        let report = match (bridge, result) {
            (false, Rdfs12SchemaOutcome::NotEntailed { report, .. })
            | (true, Rdfs12SchemaOutcome::Entailed(report)) => report,
            (_, other) => panic!("wrong schema decision: {other:?}"),
        };
        assert!(report.structural.inferred > 0 && report.structural.rounds > 1);
        assert!(report.matching.steps > report.initial_state_steps);
    }
}

#[tokio::test]
async fn chains_and_cycles_close_without_confusing_class_and_property_extensions() {
    let mut f = Schema::new(true);
    f.fixture
        .store
        .inner
        .asserted
        .insert([f.r, f.subproperty, f.q]);
    let source = f.fixture.store.snapshot().await.unwrap();
    // Ordinary classes can contain every resource in the countermodel while their
    // binary property extensions remain empty: class membership is not a relation.
    let target = target([[f.a, f.class, f.b]]).await;
    assert!(matches!(
        checker()
            .run(&source, &mut f.fixture.store, &target, &f.fixture.access)
            .await
            .unwrap(),
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
    assert!(f.fixture.store.inner.inferred.contains(&[f.a, f.r, f.b]));
}

#[tokio::test]
async fn the_original_read_only_fragment_does_not_accept_the_broader_schema() {
    let mut f = Schema::new(true);
    let source = f.fixture.store.snapshot().await.unwrap();
    let target = target([[f.a, f.q, f.b]]).await;
    assert!(matches!(
        Rdfs12FragmentEntailment::new(limits(100000))
            .check(&source, &target, &f.fixture.access)
            .await
            .unwrap(),
        Rdfs12FragmentOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::UnsupportedSourceSchema,
            ..
        }
    ));
    assert!(f.fixture.store.inner.inferred.is_empty());
}

#[tokio::test]
async fn required_property_claims_never_use_selective_absence_certificates() {
    for declared in [false, true] {
        let mut f = Schema::new(false);
        let property = f
            .fixture
            .iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#Property");
        let subject = if declared { f.r } else { f.q }; // domain subject or subproperty endpoint.
        let source = f.fixture.store.snapshot().await.unwrap();
        let target = target([[subject, 1, property]]).await;
        assert!(matches!(
            checker()
                .run(&source, &mut f.fixture.store, &target, &f.fixture.access)
                .await
                .unwrap(),
            Rdfs12SchemaOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::UnresolvedStandardConstraint,
                ..
            }
        ));
    }
}

#[tokio::test]
async fn consistent_blanks_extend_through_propagated_nested_triple_terms() {
    for conflict in [false, true] {
        let mut f = Schema::new(false);
        let source_blank = f.fixture.blank(0, "source").unwrap();
        let target_blank = f.fixture.blank(1, "target").unwrap();
        let inside = f.fixture.iri("urn:schema:inside");
        let quoted = f.fixture.quoted([source_blank, inside, f.b]).await;
        let goal = f
            .fixture
            .quoted([if conflict { f.a } else { target_blank }, inside, f.b])
            .await;
        f.fixture
            .store
            .inner
            .asserted
            .insert([source_blank, f.p, quoted]);
        let source = f.fixture.store.snapshot().await.unwrap();
        let target = target([[target_blank, f.q, goal]]).await;
        let result = checker()
            .run(&source, &mut f.fixture.store, &target, &f.fixture.access)
            .await
            .unwrap();
        assert!(matches!(
            (conflict, result),
            (true, Rdfs12SchemaOutcome::NotEntailed { .. })
                | (false, Rdfs12SchemaOutcome::Entailed(_))
        ));
    }
}

#[tokio::test]
async fn one_target_blank_is_shared_across_all_projected_roots() {
    let mut f = Schema::new(false);
    let c = f.fixture.iri("urn:schema:c");
    let d = f.fixture.iri("urn:schema:d");
    let blank = f.fixture.blank(1, "shared").unwrap();
    f.fixture.store.inner.asserted.insert([d, f.p, c]);
    let source = f.fixture.store.snapshot().await.unwrap();
    let target = target([[blank, f.q, f.b], [blank, f.q, c]]).await;
    assert!(matches!(
        checker()
            .run(&source, &mut f.fixture.store, &target, &f.fixture.access)
            .await
            .unwrap(),
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
}

#[tokio::test]
async fn foreign_or_missing_scratch_rows_fail_before_any_rule_writes() {
    for extra in [false, true] {
        let mut f = Schema::new(false);
        let source = f.fixture.store.snapshot().await.unwrap();
        if extra {
            f.fixture.store.inner.asserted.insert([f.a, f.r, f.b]);
        } else {
            f.fixture
                .store
                .inner
                .asserted
                .remove(&[f.p, f.subproperty, f.q]);
        }
        let target = target([[f.a, f.r, f.b]]).await;
        assert!(matches!(
            checker()
                .run(&source, &mut f.fixture.store, &target, &f.fixture.access)
                .await,
            Err(Rdfs12FragmentError::InitialState { .. })
        ));
        assert!(f.fixture.store.inner.inferred.is_empty());
    }
}

#[tokio::test]
async fn malformed_probes_and_late_initial_probe_eof_failures_are_errors() {
    for malformed in [false, true] {
        let mut f = Schema::new(false);
        let source = f.fixture.store.snapshot().await.unwrap();
        f.fixture.store.inner.mismatched_probe = malformed;
        f.fixture.store.inner.fail_cursor = !malformed;
        let target = target([[f.a, f.r, f.b]]).await;
        let error = checker()
            .run(&source, &mut f.fixture.store, &target, &f.fixture.access)
            .await
            .unwrap_err();
        assert!(matches!(
            (malformed, error),
            (true, Rdfs12FragmentError::InitialProbe { .. })
                | (
                    false,
                    Rdfs12FragmentError::Search(EntailmentError::Storage(_))
                )
        ));
        assert!(f.fixture.store.inner.inferred.is_empty());
    }
}

#[tokio::test]
async fn an_incomplete_core_never_becomes_a_negative_and_cannot_seed_a_retry() {
    let mut f = Schema::new(false);
    let source = f.fixture.store.snapshot().await.unwrap();
    let target = target([[f.a, f.r, f.b]]).await;
    let limited = Rdfs12SchemaEntailment::new(limits(100000), core(1));
    assert!(matches!(
        limited
            .run(&source, &mut f.fixture.store, &target, &f.fixture.access)
            .await,
        Err(Rdfs12FragmentError::Core(ReasoningError::LimitExceeded(
            Limit::Rounds
        )))
    ));
    assert!(!f.fixture.store.inner.inferred.is_empty());
    assert!(matches!(
        checker()
            .run(&source, &mut f.fixture.store, &target, &f.fixture.access)
            .await,
        Err(Rdfs12FragmentError::InitialState { .. })
    ));
}

#[tokio::test]
async fn late_core_write_failure_remains_an_error() {
    let mut f = Schema::new(false);
    let source = f.fixture.store.snapshot().await.unwrap();
    let target = target([[f.a, f.r, f.b]]).await;
    f.fixture.store.inner.fail_after_writes = Some(2);
    assert!(matches!(
        checker()
            .run(&source, &mut f.fixture.store, &target, &f.fixture.access)
            .await,
        Err(Rdfs12FragmentError::Core(ReasoningError::Storage(_)))
    ));
    assert_eq!(f.fixture.store.inner.inferred.len(), 2);
}

#[tokio::test]
async fn identity_checks_and_matching_share_the_same_step_budget() {
    let mut f = Schema::new(false);
    let source = f.fixture.store.snapshot().await.unwrap();
    let goal = target([[f.a, f.r, f.b]]).await;
    let Rdfs12SchemaOutcome::NotEntailed { report, .. } = checker()
        .run(&source, &mut f.fixture.store, &goal, &f.fixture.access)
        .await
        .unwrap()
    else {
        panic!("expected countermodel")
    };
    let mut second = Schema::new(false);
    let source = second.fixture.store.snapshot().await.unwrap();
    let limited = Rdfs12SchemaEntailment::new(limits(report.initial_state_steps), core(32));
    assert!(matches!(
        limited
            .run(
                &source,
                &mut second.fixture.store,
                &goal,
                &second.fixture.access
            )
            .await,
        Err(Rdfs12FragmentError::Search(EntailmentError::StepLimit))
    ));
}
