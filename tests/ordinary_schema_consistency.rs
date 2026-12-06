//! Model existence requires complete literal-free schema admission, not saturation.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12FragmentLimits, Rdfs12FragmentRestriction,
        Rdfs12SchemaConsistencyOutcome, Rdfs12SchemaEntailment,
    },
    reasoning::{LiteralRole, OccurrenceLimits, ReasoningStore},
};
use source_support::Fixture;
use std::num::{NonZeroU32, NonZeroU64};

fn checker() -> Rdfs12SchemaEntailment {
    let u = |n| NonZeroU32::new(n).unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            OccurrenceLimits::new(u(16), n(1000), n(10000)),
            // Consistency admission performs no matching or structural execution.
            EntailmentLimits::new(u(1), u(1), u(1), n(1)),
            u(4096),
        ),
        inference_engine::reasoning::RunLimits::new(u(1), n(1), n(1)),
    )
}

#[tokio::test]
async fn property_and_class_roles_coexist_without_running_the_rule_executor() {
    let mut f = Fixture::new();
    let property = f.iri("urn:consistent:property");
    let class = f.iri("urn:consistent:class");
    let property_class = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#Property");
    f.store
        .inner
        .asserted
        .extend([[property, 1, property_class], [class, 2, property]]);
    let source = f.store.snapshot().await.unwrap();
    let result = checker()
        .check_consistency(&source, &f.access)
        .await
        .unwrap();
    let Rdfs12SchemaConsistencyOutcome::Consistent(report) = &result else {
        panic!("ordinary schema has the explicit standard model");
    };
    assert_eq!(report.source_occurrences, 6);
    assert!(f.store.inner.inferred.is_empty());
    assert!(f.store.inner.evidence.is_empty());
    assert_eq!(f.store.inner.snapshot_calls, 1);
    let json = serde_json::to_vec(&result).unwrap();
    assert_eq!(
        serde_json::from_slice::<Rdfs12SchemaConsistencyOutcome<u64>>(&json).unwrap(),
        result
    );
    let binary = postcard::to_allocvec(&result).unwrap();
    assert_eq!(
        postcard::from_bytes::<Rdfs12SchemaConsistencyOutcome<u64>>(&binary).unwrap(),
        result
    );
}

#[tokio::test]
async fn all_admitted_schema_forms_scoped_blanks_and_recursive_data_have_a_model() {
    let mut f = Fixture::new();
    let a = f.blank(0, "source").unwrap();
    let p = f.iri("urn:consistent:p");
    let q = f.iri("urn:consistent:q");
    let class = f.iri("urn:consistent:C");
    let other = f.iri("urn:consistent:D");
    let sp = f.iri("http://www.w3.org/2000/01/rdf-schema#subPropertyOf");
    let domain = f.iri("http://www.w3.org/2000/01/rdf-schema#domain");
    let range = f.iri("http://www.w3.org/2000/01/rdf-schema#range");
    let resource = f.iri("http://www.w3.org/2000/01/rdf-schema#Resource");
    let meta = f.iri("http://www.w3.org/2000/01/rdf-schema#Class");
    let prop = f.iri("http://www.w3.org/2000/01/rdf-schema#Proposition");
    let property = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#Property");
    let quote = f.quoted([class, 2, resource]).await;
    let nested = f.quoted([a, p, quote]).await;
    f.store.inner.asserted.extend([
        [p, sp, q],
        [q, sp, p],
        [p, domain, class],
        [q, range, other],
        [class, 2, other],
        [other, 2, class],
        [a, 1, class],
        [resource, 2, meta],
        [prop, 2, property],
        [p, 1, property],
        [a, p, nested],
    ]);
    let source = f.store.snapshot().await.unwrap();
    let result = checker()
        .check_consistency(&source, &f.access)
        .await
        .unwrap();
    let Rdfs12SchemaConsistencyOutcome::Consistent(report) = result else {
        panic!("admitted source: {result:?}");
    };
    assert_eq!(report.source_occurrences, 39);
    assert!(f.store.inner.inferred.is_empty());
}

#[tokio::test]
async fn empty_source_has_a_model_without_a_target_or_diagnostic_search() {
    let mut f = Fixture::new();
    let source = f.store.snapshot().await.unwrap();
    let Rdfs12SchemaConsistencyOutcome::Consistent(report) = checker()
        .check_consistency(&source, &f.access)
        .await
        .unwrap()
    else {
        panic!("empty source is satisfiable");
    };
    assert_eq!(report.source_occurrences, 0);
}

#[tokio::test]
async fn a_late_literal_at_root_or_nested_depth_excludes_the_model_theorem() {
    for nested in [false, true] {
        let mut f = Fixture::new();
        let a = f.iri("urn:consistent:a");
        let p = f.iri("urn:consistent:p");
        let literal = f.literal("no payload reads permitted");
        let object = if nested {
            f.quoted([a, p, literal]).await
        } else {
            literal
        };
        f.store.inner.asserted.extend([[a, p, a], [a, p, object]]);
        let source = f.store.snapshot().await.unwrap();
        let Rdfs12SchemaConsistencyOutcome::Unsupported {
            restriction,
            occurrence,
        } = checker()
            .check_consistency(&source, &f.access)
            .await
            .unwrap()
        else {
            panic!("literal source is outside this theorem");
        };
        assert_eq!(restriction, Rdfs12FragmentRestriction::Literal);
        assert_eq!(occurrence.term, literal);
        assert_eq!(occurrence.role, LiteralRole::Source);
        assert_eq!(
            occurrence.path.positions().count(),
            if nested { 2 } else { 1 }
        );
    }
}

#[tokio::test]
async fn fixed_datatype_memberships_and_unsupported_schema_are_unknown_not_consistent() {
    for object in [
        "http://www.w3.org/2001/XMLSchema#string",
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#langString",
        "http://www.w3.org/2000/01/rdf-schema#Literal",
    ] {
        let mut f = Fixture::new();
        let a = f.iri("urn:consistent:a");
        let p = f.iri("urn:consistent:p");
        let class = f.iri(object);
        f.store.inner.asserted.extend([[a, p, a], [a, 1, class]]);
        let source = f.store.snapshot().await.unwrap();
        assert!(matches!(
            checker()
                .check_consistency(&source, &f.access)
                .await
                .unwrap(),
            Rdfs12SchemaConsistencyOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::UnsupportedSourceSchema,
                ..
            }
        ));
    }
}

#[tokio::test]
async fn every_reserved_schema_endpoint_and_generalized_position_stays_excluded() {
    for schema in ["subClassOf", "subPropertyOf", "domain", "range"] {
        for subject in [false, true] {
            let mut f = Fixture::new();
            let a = f.iri("urn:consistent:a");
            let p = f.iri(&format!("http://www.w3.org/2000/01/rdf-schema#{schema}"));
            let reserved = f.iri("http://www.w3.org/2001/XMLSchema#string");
            f.store.inner.asserted.insert(if subject {
                [reserved, p, a]
            } else {
                [a, p, reserved]
            });
            let source = f.store.snapshot().await.unwrap();
            assert!(matches!(
                checker()
                    .check_consistency(&source, &f.access)
                    .await
                    .unwrap(),
                Rdfs12SchemaConsistencyOutcome::Unsupported {
                    restriction: Rdfs12FragmentRestriction::UnsupportedSourceSchema,
                    ..
                }
            ));
        }
    }
    for quote_subject in [false, true] {
        let mut f = Fixture::new();
        let a = f.iri("urn:consistent:a");
        let p = f.iri("urn:consistent:p");
        let blank = f.blank(0, "predicate").unwrap();
        let quote = f.quoted([a, p, a]).await;
        f.store.inner.asserted.insert(if quote_subject {
            [quote, p, a]
        } else {
            [a, blank, a]
        });
        let source = f.store.snapshot().await.unwrap();
        assert!(matches!(
            checker()
                .check_consistency(&source, &f.access)
                .await
                .unwrap(),
            Rdfs12SchemaConsistencyOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::GeneralizedPosition,
                ..
            }
        ));
    }
}
