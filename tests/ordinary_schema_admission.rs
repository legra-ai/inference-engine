//! The larger countermodel grammar still excludes unsupported semantic constraints.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12FragmentLimits, Rdfs12FragmentRestriction, Rdfs12SchemaEntailment,
        Rdfs12SchemaOutcome, Rdfs12SchemaRefutation,
    },
    reasoning::{OccurrenceLimits, ReasoningStore},
};
use source_support::{Fixture, MemoryStore};
use std::num::{NonZeroU32, NonZeroU64};
fn checker() -> Rdfs12SchemaEntailment {
    let u = |n| NonZeroU32::new(n).unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            OccurrenceLimits::new(u(16), n(1000), n(10000)),
            EntailmentLimits::new(u(32), u(32), u(128), n(100000)),
            u(4096),
        ),
        source_support::context_config().target.structural,
    )
}
async fn target(
    rows: impl IntoIterator<Item = [u64; 3]>,
) -> <MemoryStore as ReasoningStore>::Snapshot {
    MemoryStore::new(rows).snapshot().await.unwrap()
}

#[tokio::test]
async fn reserved_schema_endpoints_remain_outside_the_countermodel_grammar() {
    for schema in ["subClassOf", "subPropertyOf", "domain", "range"] {
        for subject in [false, true] {
            let mut f = Fixture::new();
            let a = f.iri("urn:guard:a");
            let p = f.iri("urn:guard:p");
            let b = f.iri("urn:guard:b");
            let class = f.iri("urn:guard:C");
            let predicate = f.iri(&format!("http://www.w3.org/2000/01/rdf-schema#{schema}"));
            let reserved = f.iri(if subject {
                "http://www.w3.org/1999/02/22-rdf-syntax-ns#nil"
            } else {
                "http://www.w3.org/2001/XMLSchema#string"
            });
            f.store.inner.asserted.insert(if subject {
                [reserved, predicate, class]
            } else {
                [p, predicate, reserved]
            });
            let source = f.store.snapshot().await.unwrap();
            let goal = target([[a, p, b]]).await;
            let outcome = checker()
                .run(&source, &mut f.store, &goal, &f.access)
                .await
                .unwrap();
            if !subject && matches!(schema, "domain" | "range") {
                // A fixed-datatype declaration of an unused property holds in the
                // model with an empty extension; the ordinary projection then fails.
                assert!(matches!(
                    outcome,
                    Rdfs12SchemaOutcome::NotEntailed {
                        refutation: Rdfs12SchemaRefutation::OrdinaryProjection,
                        ..
                    }
                ));
                continue;
            }
            assert!(matches!(
                outcome,
                Rdfs12SchemaOutcome::Unsupported {
                    restriction: Rdfs12FragmentRestriction::UnsupportedSourceSchema,
                    ..
                }
            ));
            assert!(f.store.inner.inferred.is_empty());
        }
    }
}

#[tokio::test]
async fn types_into_ordinary_classes_allow_scoped_blanks_and_standard_named_subjects() {
    for blank in [false, true] {
        let mut f = Fixture::new();
        let a = f.iri("urn:guard:a");
        let p = f.iri("urn:guard:p");
        let b = f.iri("urn:guard:b");
        let class = f.iri("urn:guard:C");
        let subject = if blank {
            f.blank(0, "source").unwrap()
        } else {
            f.iri("http://www.w3.org/2000/01/rdf-schema#Resource")
        };
        f.store.inner.asserted.insert([subject, 1, class]);
        let source = f.store.snapshot().await.unwrap();
        let goal = target([[a, p, b]]).await;
        assert!(matches!(
            checker()
                .run(&source, &mut f.store, &goal, &f.access)
                .await
                .unwrap(),
            Rdfs12SchemaOutcome::NotEntailed { .. }
        ));
    }
}

#[tokio::test]
async fn a_fixed_datatype_membership_is_not_admitted_as_an_ordinary_class() {
    let mut f = Fixture::new();
    let a = f.iri("urn:guard:a");
    let p = f.iri("urn:guard:p");
    let b = f.iri("urn:guard:b");
    let datatype = f.iri("http://www.w3.org/2001/XMLSchema#string");
    f.store.inner.asserted.insert([a, 1, datatype]);
    let source = f.store.snapshot().await.unwrap();
    let goal = target([[a, p, b]]).await;
    assert!(matches!(
        checker()
            .run(&source, &mut f.store, &goal, &f.access)
            .await
            .unwrap(),
        Rdfs12SchemaOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::UnsupportedSourceSchema,
            ..
        }
    ));
    assert!(f.store.inner.inferred.is_empty());
}

#[tokio::test]
async fn nested_schema_terms_are_data_and_never_activate_property_propagation() {
    let mut f = Fixture::new();
    let a = f.iri("urn:guard:a");
    let p = f.iri("urn:guard:p");
    let r = f.iri("urn:guard:r");
    let sp = f.iri("http://www.w3.org/2000/01/rdf-schema#subPropertyOf");
    let quote = f.quoted([p, sp, r]).await;
    f.store.inner.asserted.insert([a, p, quote]);
    let source = f.store.snapshot().await.unwrap();
    let goal = target([[a, r, quote]]).await;
    assert!(matches!(
        checker()
            .run(&source, &mut f.store, &goal, &f.access)
            .await
            .unwrap(),
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
    assert!(!f.store.inner.inferred.contains(&[p, sp, r]));
}

#[tokio::test]
async fn a_later_target_literal_invalidates_the_whole_admission_before_writes() {
    let mut f = Fixture::new();
    let a = f.iri("urn:guard:a");
    let p = f.iri("urn:guard:p");
    let b = f.iri("urn:guard:b");
    let literal = f.literal("do not inspect lexical values");
    f.store.inner.asserted.insert([a, p, b]);
    let source = f.store.snapshot().await.unwrap();
    let goal = target([[a, p, b], [a, p, literal]]).await;
    assert!(matches!(
        checker()
            .run(&source, &mut f.store, &goal, &f.access)
            .await
            .unwrap(),
        Rdfs12SchemaOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::Literal,
            ..
        }
    ));
    assert!(f.store.inner.inferred.is_empty());
}

#[tokio::test]
async fn a_literal_nested_in_source_data_remains_unsupported() {
    let mut f = Fixture::new();
    let a = f.iri("urn:guard:a");
    let p = f.iri("urn:guard:p");
    let b = f.iri("urn:guard:b");
    let literal = f.literal("nested");
    let quote = f.quoted([a, p, literal]).await;
    f.store.inner.asserted.insert([a, p, quote]);
    let source = f.store.snapshot().await.unwrap();
    let goal = target([[a, p, b]]).await;
    assert!(matches!(
        checker()
            .run(&source, &mut f.store, &goal, &f.access)
            .await
            .unwrap(),
        Rdfs12SchemaOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::Literal,
            ..
        }
    ));
    assert!(f.store.inner.inferred.is_empty());
}

#[tokio::test]
async fn generalized_source_positions_are_rejected_before_the_core() {
    for predicate in [false, true] {
        let mut f = Fixture::new();
        let a = f.iri("urn:guard:a");
        let p = f.iri("urn:guard:p");
        let b = f.iri("urn:guard:b");
        let blank = f.blank(0, "predicate").unwrap();
        let quote = f.quoted([a, p, b]).await;
        f.store.inner.asserted.insert(if predicate {
            [a, blank, b]
        } else {
            [quote, p, b]
        });
        let source = f.store.snapshot().await.unwrap();
        let goal = target([[a, p, b]]).await;
        assert!(matches!(
            checker()
                .run(&source, &mut f.store, &goal, &f.access)
                .await
                .unwrap(),
            Rdfs12SchemaOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::GeneralizedPosition,
                ..
            }
        ));
        assert!(f.store.inner.inferred.is_empty());
    }
}
