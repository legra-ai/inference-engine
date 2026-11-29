//! Projection decisions preserve existential bindings and incomplete work errors.
mod projection_support;
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentError, EntailmentLimits, Rdfs12FragmentEntailment, Rdfs12FragmentError,
        Rdfs12FragmentLimits, Rdfs12FragmentOutcome, Rdfs12FragmentRestriction,
    },
    reasoning::{LiteralRole, OccurrenceLimits, ReasoningStore, TermPosition},
};
use source_support::{Fixture, MemoryStore};
use std::num::{NonZeroU32, NonZeroU64};
fn u(v: u32) -> NonZeroU32 {
    NonZeroU32::new(v).unwrap()
}
fn n(v: u64) -> NonZeroU64 {
    NonZeroU64::new(v).unwrap()
}
fn limits(steps: u64, patterns: u32) -> Rdfs12FragmentLimits {
    Rdfs12FragmentLimits::new(
        OccurrenceLimits::new(u(16), n(10000), n(100000)),
        EntailmentLimits::new(u(patterns), u(32), u(128), n(steps)),
        u(4096),
    )
}
#[tokio::test]
async fn shared_blank_conflicts_decide_negative_but_a_matching_projection_is_inconclusive() {
    for conflict in [true, false] {
        let mut f = Fixture::new();
        let s = f.iri("urn:s");
        let t = f.iri("urn:t");
        let p = f.iri("urn:p");
        let a = f.iri("urn:a");
        let b = f.iri("urn:b");
        let first = f.quoted([a, p, b]).await;
        let second = if conflict {
            f.quoted([b, p, a]).await
        } else {
            first
        };
        let blank = f.blank(1, "shared").unwrap();
        let rdf_type = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#type");
        let proposition = f.iri("http://www.w3.org/2000/01/rdf-schema#Proposition");
        f.store
            .inner
            .asserted
            .extend([[s, p, first], [t, p, second]]);
        let source = f.store.snapshot().await.unwrap();
        let goal = MemoryStore::new([[s, p, blank], [t, p, blank], [blank, rdf_type, proposition]])
            .snapshot()
            .await
            .unwrap();
        let result = Rdfs12FragmentEntailment::new(limits(10000, 16))
            .check(&source, &goal, &f.access)
            .await
            .unwrap();
        if conflict {
            let Rdfs12FragmentOutcome::NotEntailed { report, .. } = result else {
                panic!("shared blank must retain its conflicting assignment")
            };
            assert_eq!(report.projected_target_triples, 2);
        } else {
            let Rdfs12FragmentOutcome::Unsupported {
                restriction,
                occurrence,
            } = result
            else {
                panic!("projection success cannot prove the standard tail")
            };
            assert_eq!(
                restriction,
                Rdfs12FragmentRestriction::UnresolvedStandardConstraint
            );
            assert_eq!(occurrence.role, LiteralRole::TargetContext);
            assert_eq!(occurrence.root, [blank, rdf_type, proposition]);
            assert_eq!(
                occurrence.path.positions().copied().collect::<Vec<_>>(),
                [TermPosition::Predicate]
            );
            let ordinary = MemoryStore::new([[s, p, blank], [t, p, blank]])
                .snapshot()
                .await
                .unwrap();
            assert!(matches!(
                Rdfs12FragmentEntailment::new(limits(10000, 16))
                    .check(&source, &ordinary, &f.access)
                    .await
                    .unwrap(),
                Rdfs12FragmentOutcome::Entailed(_)
            ));
        }
    }
}
#[tokio::test]
async fn an_inner_and_outer_blank_use_one_binding_across_all_projected_patterns() {
    for conflict in [true, false] {
        let mut f = Fixture::new();
        let s = f.iri("urn:s");
        let p = f.iri("urn:p");
        let a = f.iri("urn:a");
        let b = f.iri("urn:b");
        let inner = f.quoted([a, p, b]).await;
        let outer = f.quoted([a, p, inner]).await;
        let blank = f.blank(1, "nested").unwrap();
        let pattern = f.quoted([a, p, blank]).await;
        let rdf_type = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#type");
        let proposition = f.iri("http://www.w3.org/2000/01/rdf-schema#Proposition");
        f.store.inner.asserted.insert([s, p, outer]);
        if !conflict {
            f.store.inner.asserted.insert([s, p, inner]);
        }
        let source = f.store.snapshot().await.unwrap();
        let target = MemoryStore::new([
            [s, p, pattern],
            [s, p, blank],
            [blank, rdf_type, proposition],
        ])
        .snapshot()
        .await
        .unwrap();
        let result = Rdfs12FragmentEntailment::new(limits(10000, 16))
            .check(&source, &target, &f.access)
            .await
            .unwrap();
        if conflict {
            assert!(matches!(result, Rdfs12FragmentOutcome::NotEntailed { .. }));
        } else {
            assert!(matches!(
                result,
                Rdfs12FragmentOutcome::Unsupported {
                    restriction: Rdfs12FragmentRestriction::UnresolvedStandardConstraint,
                    ..
                }
            ));
        }
    }
}
#[tokio::test]
async fn different_target_blanks_may_share_a_source_value_inside_a_quote() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let x = f.blank(1, "x").unwrap();
    let y = f.blank(1, "y").unwrap();
    let quote = f.quoted([a, p, a]).await;
    let pattern = f.quoted([x, p, y]).await;
    f.store.inner.asserted.insert([a, p, quote]);
    let source = f.store.snapshot().await.unwrap();
    let target = MemoryStore::new([[x, p, pattern]])
        .snapshot()
        .await
        .unwrap();
    assert!(matches!(
        Rdfs12FragmentEntailment::new(limits(10000, 16))
            .check(&source, &target, &f.access)
            .await
            .unwrap(),
        Rdfs12FragmentOutcome::Entailed(_)
    ));
}
#[tokio::test]
async fn skipped_standard_constraints_are_metered_and_do_not_consume_retained_pattern_slots() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let b = f.iri("urn:b");
    let rdf_type = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#type");
    let class = f.iri("http://www.w3.org/2000/01/rdf-schema#Class");
    let mut rows = vec![[a, p, b]];
    // bounded: exactly 32 skipped constraints and one ordinary target pattern.
    for i in 0..32 {
        rows.push([f.iri(&format!("urn:skip:{i}")), rdf_type, class]);
    }
    let source = f.store.snapshot().await.unwrap();
    let target = MemoryStore::new(rows).snapshot().await.unwrap();
    assert!(matches!(
        Rdfs12FragmentEntailment::new(limits(8, 1))
            .check(&source, &target, &f.access)
            .await,
        Err(Rdfs12FragmentError::Search(EntailmentError::StepLimit))
    ));
    let result = Rdfs12FragmentEntailment::new(limits(10000, 1))
        .check(&source, &target, &f.access)
        .await
        .unwrap();
    let Rdfs12FragmentOutcome::NotEntailed { report, .. } = result else {
        panic!("ordinary missing assertion has a countermodel")
    };
    assert_eq!(report.projected_target_triples, 1);
    assert!(report.search_steps >= 66);
}
#[tokio::test]
async fn projection_eof_errors_after_successful_admission_never_become_negative() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let b = f.iri("urn:b");
    let source = f.store.snapshot().await.unwrap();
    let target = projection_support::SecondScanFailure::new(
        MemoryStore::new([[a, p, b]]).snapshot().await.unwrap(),
    );
    assert!(matches!(
        Rdfs12FragmentEntailment::new(limits(10000, 16))
            .check(&source, &target, &f.access)
            .await,
        Err(Rdfs12FragmentError::Search(EntailmentError::Storage(_)))
    ));
}

#[tokio::test]
async fn target_literal_admission_completes_before_a_missing_ordinary_pattern_can_be_negative() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let b = f.iri("urn:b");
    let literal = f.literal("excluded\0literal");
    let source = f.store.snapshot().await.unwrap();
    let target = MemoryStore::new([[a, p, b], [b, p, literal]])
        .snapshot()
        .await
        .unwrap();
    assert!(matches!(
        Rdfs12FragmentEntailment::new(limits(10000, 16))
            .check(&source, &target, &f.access)
            .await
            .unwrap(),
        Rdfs12FragmentOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::Literal,
            ..
        }
    ));
}

#[tokio::test]
async fn generalized_target_positions_are_rejected_before_projected_matching() {
    for position in 0..3 {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let b = f.iri("urn:b");
        let blank = f.blank(1, "predicate").unwrap();
        let (root, path) = match position {
            0 => ([a, blank, b], vec![TermPosition::Predicate]),
            1 => (
                [a, p, f.quoted([a, blank, b]).await],
                vec![TermPosition::Object, TermPosition::Predicate],
            ),
            _ => (
                [f.quoted([a, p, b]).await, p, b],
                vec![TermPosition::Subject],
            ),
        };
        let source = f.store.snapshot().await.unwrap();
        let target = MemoryStore::new([root]).snapshot().await.unwrap();
        let result = Rdfs12FragmentEntailment::new(limits(10000, 16))
            .check(&source, &target, &f.access)
            .await
            .unwrap();
        let Rdfs12FragmentOutcome::Unsupported {
            restriction,
            occurrence,
        } = result
        else {
            panic!("generalized target has no normative countermodel certificate")
        };
        assert_eq!(restriction, Rdfs12FragmentRestriction::GeneralizedPosition);
        assert_eq!(occurrence.role, LiteralRole::TargetContext);
        assert_eq!(occurrence.root, root);
        assert_eq!(
            occurrence.path.positions().copied().collect::<Vec<_>>(),
            path
        );
    }
}
#[tokio::test]
async fn an_empty_ordinary_projection_does_not_prove_a_standard_only_target() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let rdf_type = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#type");
    let class = f.iri("http://www.w3.org/2000/01/rdf-schema#Class");
    let source = f.store.snapshot().await.unwrap();
    let target = MemoryStore::new([[a, rdf_type, class]])
        .snapshot()
        .await
        .unwrap();
    assert!(matches!(
        Rdfs12FragmentEntailment::new(limits(10000, 16))
            .check(&source, &target, &f.access)
            .await
            .unwrap(),
        Rdfs12FragmentOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::UnresolvedStandardConstraint,
            ..
        }
    ));
}
#[tokio::test]
async fn post_admission_predicate_metadata_failures_never_become_negative() {
    use projection_support::{FaultAccess, MetadataFault, SignalSource};
    use std::sync::{Arc, atomic::AtomicBool};
    for fault in [
        MetadataFault::Storage,
        MetadataFault::Missing,
        MetadataFault::OverCap,
    ] {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let b = f.iri("urn:b");
        let active = Arc::new(AtomicBool::new(false));
        let access = FaultAccess {
            inner: &f.access,
            active: active.clone(),
            fault,
        };
        let source = f.store.snapshot().await.unwrap();
        let target = SignalSource::new(
            MemoryStore::new([[a, p, b]]).snapshot().await.unwrap(),
            active,
        );
        let result = Rdfs12FragmentEntailment::new(limits(10000, 16))
            .check(&source, &target, &access)
            .await;
        assert!(matches!(
            result,
            Err(Rdfs12FragmentError::Search(
                EntailmentError::Storage(_) | EntailmentError::TargetSelectionMetadata
            ))
        ));
    }
}
