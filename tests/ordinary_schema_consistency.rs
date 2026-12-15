//! Model existence requires complete schema and literal admission, not saturation.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12FragmentLimits, Rdfs12FragmentRestriction,
        Rdfs12SchemaConsistencyOutcome, Rdfs12SchemaEntailment,
    },
    reasoning::{LiteralRole, OccurrenceLimits, Rdf12SourceDiagnostic, ReasoningStore},
};
use rdf_structural_model::{BaseDirection, LanguageTag, Literal};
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
        .check_consistency(&source, &f.access, 1_000_000)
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
        .check_consistency(&source, &f.access, 1_000_000)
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
        .check_consistency(&source, &f.access, 1_000_000)
        .await
        .unwrap()
    else {
        panic!("empty source is satisfiable");
    };
    assert_eq!(report.source_occurrences, 0);
}

#[tokio::test]
async fn valid_literals_at_root_and_nested_depth_have_a_model() {
    for nested in [false, true] {
        let mut f = Fixture::new();
        let a = f.iri("urn:consistent:a");
        let p = f.iri("urn:consistent:p");
        let literal = f.literal("the payload is inspected through EOF");
        let object = if nested {
            f.quoted([a, p, literal]).await
        } else {
            literal
        };
        f.store.inner.asserted.extend([[a, p, a], [a, p, object]]);
        let source = f.store.snapshot().await.unwrap();
        let Rdfs12SchemaConsistencyOutcome::Consistent(report) = checker()
            .check_consistency(&source, &f.access, 1_000_000)
            .await
            .unwrap()
        else {
            panic!("valid literal source has the extended model");
        };
        assert_eq!(report.literal_occurrences, 1);
        assert_eq!(
            report.lexical_bytes,
            "the payload is inspected through EOF".len() as u64
        );
    }
}

#[tokio::test]
async fn opaque_numeric_literals_and_all_mandatory_datatypes_use_the_default_map() {
    let mut f = Fixture::new();
    let a = f.iri("urn:literal:a");
    let p = f.iri("urn:literal:p");
    let language = LanguageTag::try_new("EN-us".to_owned()).unwrap();
    let integer = Literal::typed(
        "",
        iri_rfc3987::Iri::parse("http://www.w3.org/2001/XMLSchema#integer")
            .unwrap()
            .into(),
    )
    .unwrap();
    // Bounded: four authored literal forms, including an opaque malformed integer.
    let forms = [
        (integer, "not an integer\0"),
        (Literal::string(""), "é"),
        (Literal::language_tagged("", language.clone()), "日本"),
        (
            Literal::directional("", language, BaseDirection::Rtl),
            "abc",
        ),
    ];
    let bytes = forms.iter().map(|(_, text)| text.len() as u64).sum();
    for (literal, text) in forms {
        let id = f.literal_metadata(text, literal.metadata().clone());
        f.store.inner.asserted.insert([a, p, id]);
    }
    let source = f.store.snapshot().await.unwrap();
    let Rdfs12SchemaConsistencyOutcome::Consistent(report) = checker()
        .check_consistency(&source, &f.access, bytes)
        .await
        .unwrap()
    else {
        panic!("opaque values and valid mandatory values have a model");
    };
    assert_eq!(report.literal_occurrences, 4);
    assert_eq!(report.lexical_bytes, bytes);
    assert!(f.store.inner.inferred.is_empty());
}

#[tokio::test]
async fn ill_typed_root_and_quoted_literals_retain_exact_source_witnesses() {
    for nested in [false, true] {
        let mut f = Fixture::new();
        let a = f.iri("urn:illtyped:a");
        let p = f.iri("urn:illtyped:p");
        let bad = f.literal("head\0tail");
        let object = if nested {
            f.quoted([a, p, bad]).await
        } else {
            bad
        };
        f.store.inner.asserted.extend([[a, p, a], [a, p, object]]);
        let source = f.store.snapshot().await.unwrap();
        let result = checker()
            .check_consistency(&source, &f.access, 9)
            .await
            .unwrap();
        let Rdfs12SchemaConsistencyOutcome::Inconsistent {
            report,
            diagnostic:
                Rdf12SourceDiagnostic::IllTypedLiteral {
                    occurrence,
                    lexical_bytes,
                    violation,
                },
        } = &result
        else {
            panic!("recognized lexical failure must be inconsistent");
        };
        assert_eq!(report.literal_occurrences, 1);
        assert_eq!(report.lexical_bytes, 9);
        assert_eq!(*lexical_bytes, 9);
        assert_eq!(occurrence.literal, bad);
        assert_eq!(occurrence.root, [a, p, object]);
        assert_eq!(occurrence.role, LiteralRole::Source);
        assert_eq!(
            occurrence.path.positions().count(),
            if nested { 2 } else { 1 }
        );
        assert_eq!(violation.fragment_offset, 0);
        assert_eq!(violation.error.byte_offset(), 4);
        assert_eq!(violation.error.character(), '\0');
        assert_eq!(
            serde_json::from_slice::<Rdfs12SchemaConsistencyOutcome<u64>>(
                &serde_json::to_vec(&result).unwrap()
            )
            .unwrap(),
            result
        );
        assert_eq!(
            postcard::from_bytes::<Rdfs12SchemaConsistencyOutcome<u64>>(
                &postcard::to_allocvec(&result).unwrap()
            )
            .unwrap(),
            result
        );
    }
}

#[tokio::test]
async fn aggregate_bytes_include_repeated_literals_and_zero_requires_empty_eof() {
    let mut f = Fixture::new();
    let a = f.iri("urn:bytes:a");
    let b = f.iri("urn:bytes:b");
    let p = f.iri("urn:bytes:p");
    let value = f.literal("abc");
    f.store
        .inner
        .asserted
        .extend([[a, p, value], [b, p, value]]);
    let source = f.store.snapshot().await.unwrap();
    assert!(matches!(
        checker().check_consistency(&source, &f.access, 5).await,
        Err(inference_engine::entailment::Rdfs12FragmentError::Literal {
            error: inference_engine::reasoning::LiteralError::ByteLimit,
            ..
        })
    ));
    let Rdfs12SchemaConsistencyOutcome::Consistent(report) = checker()
        .check_consistency(&source, &f.access, 6)
        .await
        .unwrap()
    else {
        panic!("exact cap");
    };
    assert_eq!((report.literal_occurrences, report.lexical_bytes), (2, 6));
    let empty = f.literal("");
    f.store.inner.asserted.clear();
    f.store.inner.asserted.insert([a, p, empty]);
    let source = f.store.snapshot().await.unwrap();
    let Rdfs12SchemaConsistencyOutcome::Consistent(report) = checker()
        .check_consistency(&source, &f.access, 0)
        .await
        .unwrap()
    else {
        panic!("empty EOF");
    };
    assert_eq!((report.literal_occurrences, report.lexical_bytes), (1, 0));
}

#[tokio::test]
async fn literal_consistency_does_not_admit_literal_bearing_negative_entailment() {
    let mut f = Fixture::new();
    let a = f.iri("urn:separate:a");
    let p = f.iri("urn:separate:p");
    let literal = f.literal("valid");
    f.store.inner.asserted.insert([a, p, literal]);
    let source = f.store.snapshot().await.unwrap();
    assert!(matches!(
        checker()
            .check_consistency(&source, &f.access, 5)
            .await
            .unwrap(),
        Rdfs12SchemaConsistencyOutcome::Consistent(_)
    ));
    let target = source_support::MemoryStore::new([])
        .snapshot()
        .await
        .unwrap();
    assert!(matches!(
        checker()
            .run(&source, &mut f.store, &target, &f.access)
            .await
            .unwrap(),
        inference_engine::entailment::Rdfs12SchemaOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::Literal,
            ..
        }
    ));
    assert!(f.store.inner.inferred.is_empty());
}

#[tokio::test]
async fn literal_objects_do_not_relax_reserved_schema_or_generalized_positions() {
    for predicate in [
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#reifies",
        "http://www.w3.org/1999/02/22-rdf-syntax-ns#_1",
        "http://www.w3.org/2000/01/rdf-schema#label",
    ] {
        let mut f = Fixture::new();
        let a = f.iri("urn:guard:a");
        let p = f.iri(predicate);
        let literal = f.literal("valid");
        f.store.inner.asserted.insert([a, p, literal]);
        let source = f.store.snapshot().await.unwrap();
        assert!(matches!(
            checker()
                .check_consistency(&source, &f.access, 5)
                .await
                .unwrap(),
            Rdfs12SchemaConsistencyOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::UnsupportedSourceSchema,
                ..
            }
        ));
    }
    for position in 0..3 {
        let mut f = Fixture::new();
        let a = f.iri("urn:guard:a");
        let p = f.iri("urn:guard:p");
        let literal = f.literal("valid");
        let row = match position {
            0 => [literal, p, a],
            1 => [a, literal, a],
            _ => [a, p, f.quoted([literal, p, a]).await],
        };
        f.store.inner.asserted.insert(row);
        let source = f.store.snapshot().await.unwrap();
        assert!(matches!(
            checker()
                .check_consistency(&source, &f.access, 5)
                .await
                .unwrap(),
            Rdfs12SchemaConsistencyOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::GeneralizedPosition,
                ..
            }
        ));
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
                .check_consistency(&source, &f.access, 1_000_000)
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
                    .check_consistency(&source, &f.access, 1_000_000)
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
                .check_consistency(&source, &f.access, 1_000_000)
                .await
                .unwrap(),
            Rdfs12SchemaConsistencyOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::GeneralizedPosition,
                ..
            }
        ));
    }
}
