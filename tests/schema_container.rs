//! Generic membership does not assert any numbered container membership.
#[allow(dead_code)]
mod declaration_support;
#[allow(dead_code)]
mod schema_fault_support;
#[allow(dead_code)]
mod source_support;
use declaration_support::checker;
use inference_engine::{
    entailment::{
        EntailmentError, Rdfs12FragmentEntailment, Rdfs12FragmentError, Rdfs12FragmentOutcome,
        Rdfs12FragmentRestriction, Rdfs12SchemaOutcome, Rdfs12SchemaRefutation,
    },
    reasoning::{LiteralRole, ReasoningStore, TermPosition},
};
use source_support::{Fixture, MemoryStore};

struct Members {
    f: Fixture,
    a: u64,
    b: u64,
}
impl Members {
    fn new() -> Self {
        let mut f = Fixture::new();
        let a = f.iri("urn:container:a");
        let b = f.iri("urn:container:b");
        let member = f.iri("http://www.w3.org/2000/01/rdf-schema#member");
        f.store.inner.asserted.insert([a, member, b]);
        Self { f, a, b }
    }
    async fn decide(&mut self, goal: [u64; 3]) -> Rdfs12SchemaOutcome<u64> {
        let source = self.f.store.snapshot().await.unwrap();
        let target = MemoryStore::new([goal]).snapshot().await.unwrap();
        checker(100000)
            .run(&source, &mut self.f.store, &target, &self.f.access)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn member_does_not_force_any_canonical_numbered_property() {
    for suffix in ["1", "2", "184467440737095516160000000000000000001"] {
        let mut d = Members::new();
        let numbered = d.f.iri(&format!(
            "http://www.w3.org/1999/02/22-rdf-syntax-ns#_{suffix}"
        ));
        let goal = [d.a, numbered, d.b];
        let outcome = d.decide(goal).await;
        let Rdfs12SchemaOutcome::NotEntailed {
            report,
            refutation: Rdfs12SchemaRefutation::EmptyContainerProperty { occurrence },
        } = &outcome
        else {
            panic!("expected empty numbered-property model: {outcome:?}")
        };
        assert!(report.matching.entailed);
        assert!(report.search_steps > report.matching.steps);
        assert_eq!(occurrence.root, goal);
        assert_eq!(occurrence.term, numbered);
        assert_eq!(occurrence.role, LiteralRole::TargetContext);
        assert!(occurrence.path.positions().eq([&TermPosition::Predicate]));
        assert_eq!(
            serde_json::from_str::<Rdfs12SchemaOutcome<u64>>(
                &serde_json::to_string(&outcome).unwrap()
            )
            .unwrap(),
            outcome
        );
        assert_eq!(
            postcard::from_bytes::<Rdfs12SchemaOutcome<u64>>(
                &postcard::to_allocvec(&outcome).unwrap()
            )
            .unwrap(),
            outcome
        );
    }
}

#[tokio::test]
async fn empty_numbered_extensions_refute_even_existential_endpoints() {
    let mut d = Members::new();
    let numbered = d.f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#_1");
    let x = d.f.blank(1, "x").unwrap();
    let y = d.f.blank(1, "y").unwrap();
    assert!(matches!(
        d.decide([x, numbered, y]).await,
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
}

#[tokio::test]
async fn actual_numbered_source_assertions_remain_outside_this_empty_relation_model() {
    let mut d = Members::new();
    let numbered = d.f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#_1");
    d.f.store.inner.asserted.insert([d.a, numbered, d.b]);
    assert!(matches!(
        d.decide([d.a, numbered, d.b]).await,
        Rdfs12SchemaOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::UnsupportedSourceSchema,
            ..
        }
    ));
    assert!(d.f.store.inner.inferred.is_empty());
}

#[tokio::test]
async fn noncanonical_numbered_names_do_not_receive_a_canonical_property_certificate() {
    for suffix in ["0", "01", "+1", "1x", "١"] {
        let mut d = Members::new();
        let predicate = d.f.iri(&format!(
            "http://www.w3.org/1999/02/22-rdf-syntax-ns#_{suffix}"
        ));
        assert!(matches!(
            d.decide([d.a, predicate, d.b]).await,
            Rdfs12SchemaOutcome::Unsupported { .. }
        ));
    }
}

#[tokio::test]
async fn quoted_numbered_properties_are_terms_and_do_not_assert_membership() {
    let mut d = Members::new();
    let numbered = d.f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#_1");
    let quote = d.f.quoted([d.a, numbered, d.b]).await;
    let data = d.f.iri("urn:container:data");
    d.f.store.inner.asserted.insert([d.a, data, quote]);
    let source = d.f.store.snapshot().await.unwrap();
    let goal = MemoryStore::new([[d.a, data, quote]])
        .snapshot()
        .await
        .unwrap();
    assert!(matches!(
        checker(100000)
            .run(&source, &mut d.f.store, &goal, &d.f.access)
            .await
            .unwrap(),
        Rdfs12SchemaOutcome::Entailed(_)
    ));
    d.f.store.inner.inferred.clear();
    assert!(matches!(
        d.decide([d.a, numbered, d.b]).await,
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
}

#[tokio::test]
async fn late_target_eof_errors_and_cancellation_discard_pending_container_evidence() {
    for cancel in [false, true] {
        let mut d = Members::new();
        let numbered = d.f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#_1");
        let source = d.f.store.snapshot().await.unwrap();
        let target = MemoryStore::new([[d.a, numbered, d.b]])
            .snapshot()
            .await
            .unwrap();
        let mut scratch = schema_fault_support::Store::new(d.f.store);
        let target = schema_fault_support::Graph::new(
            target,
            3,
            !cancel,
            cancel.then(|| scratch.backend_cancel.clone()),
        );
        let result = checker(100000)
            .run(&source, &mut scratch, &target, &d.f.access)
            .await;
        if cancel {
            assert!(matches!(result, Err(Rdfs12FragmentError::Cancelled)));
        } else {
            assert!(matches!(
                result,
                Err(Rdfs12FragmentError::Search(EntailmentError::Storage(_)))
            ));
        }
    }
}

#[tokio::test]
async fn container_search_uses_the_same_cumulative_budget_as_initial_checks_and_matching() {
    let mut d = Members::new();
    let numbered = d.f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#_1");
    let Rdfs12SchemaOutcome::NotEntailed { report, .. } = d.decide([d.a, numbered, d.b]).await
    else {
        panic!("expected countermodel")
    };
    for cap in [
        report.matching.steps,
        report.search_steps - 1,
        report.search_steps,
    ] {
        let mut d = Members::new();
        let numbered = d.f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#_1");
        let source = d.f.store.snapshot().await.unwrap();
        let target = MemoryStore::new([[d.a, numbered, d.b]])
            .snapshot()
            .await
            .unwrap();
        let result = checker(cap)
            .run(&source, &mut d.f.store, &target, &d.f.access)
            .await;
        if cap == report.search_steps {
            assert!(matches!(
                result.unwrap(),
                Rdfs12SchemaOutcome::NotEntailed { .. }
            ));
        } else {
            assert!(matches!(
                result,
                Err(Rdfs12FragmentError::Search(EntailmentError::StepLimit))
            ));
        }
    }
}

#[tokio::test]
async fn reserved_schema_paths_and_explicit_membership_class_assertions_stay_excluded() {
    for case in 0..4 {
        let mut d = Members::new();
        let numbered = d.f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#_1");
        let member = d.f.iri("http://www.w3.org/2000/01/rdf-schema#member");
        let sp =
            d.f.iri("http://www.w3.org/2000/01/rdf-schema#subPropertyOf");
        let cmp =
            d.f.iri("http://www.w3.org/2000/01/rdf-schema#ContainerMembershipProperty");
        let p = d.f.iri("urn:container:p");
        let row = match case {
            0 => [p, sp, numbered],
            1 => [member, sp, numbered],
            2 => [numbered, sp, member],
            _ => [p, 1, cmp],
        };
        d.f.store.inner.asserted.insert(row);
        assert!(matches!(
            d.decide([d.a, numbered, d.b]).await,
            Rdfs12SchemaOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::UnsupportedSourceSchema,
                ..
            }
        ));
        assert!(d.f.store.inner.inferred.is_empty());
    }
}

#[tokio::test]
async fn full_literal_admission_and_the_stricter_selective_fragment_are_preserved() {
    let mut d = Members::new();
    let numbered = d.f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#_1");
    let source = d.f.store.snapshot().await.unwrap();
    let target = MemoryStore::new([[d.a, numbered, d.b]])
        .snapshot()
        .await
        .unwrap();
    assert!(matches!(
        Rdfs12FragmentEntailment::new(declaration_support::limits(100000))
            .check(&source, &target, &d.f.access)
            .await
            .unwrap(),
        Rdfs12FragmentOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::UnsupportedSourceSchema,
            ..
        }
    ));
    let literal = d.f.literal("unexamined lexical content");
    let target = MemoryStore::new([[d.a, numbered, d.b], [d.a, numbered, literal]])
        .snapshot()
        .await
        .unwrap();
    assert!(matches!(
        checker(100000)
            .run(&source, &mut d.f.store, &target, &d.f.access)
            .await
            .unwrap(),
        Rdfs12SchemaOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::Literal,
            ..
        }
    ));
    assert!(d.f.store.inner.inferred.is_empty());
}
