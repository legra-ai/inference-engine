//! Domain/range declarations are intensional relations, not all valid inclusions.
#[allow(dead_code)]
mod declaration_support;
#[allow(dead_code)]
mod source_support;
use declaration_support::{Declarations, checker};
use inference_engine::entailment::{
    Rdfs12FragmentEntailment, Rdfs12FragmentOutcome, Rdfs12FragmentRestriction,
    Rdfs12SchemaConsistencyOutcome, Rdfs12SchemaOutcome, Rdfs12SchemaRefutation,
    Rdfs12SchemaRelation,
};
use inference_engine::reasoning::ReasoningStore;
use source_support::MemoryStore;

#[tokio::test]
async fn subclass_inclusion_does_not_add_a_domain_or_range_declaration() {
    for relation in ["domain", "range"] {
        let mut d = Declarations::new(relation);
        let goal = [d.p, d.relation, d.b];
        let outcome = d
            .decide([[d.b, 1, d.class], [d.p, 1, d.legacy_property], goal])
            .await;
        let Rdfs12SchemaOutcome::NotEntailed {
            report,
            refutation:
                Rdfs12SchemaRefutation::AbsentDeclaration {
                    relation: observed,
                    occurrence,
                },
        } = &outcome
        else {
            panic!("expected declaration countermodel: {outcome:?}")
        };
        assert_eq!(
            *observed,
            if relation == "domain" {
                Rdfs12SchemaRelation::Domain
            } else {
                Rdfs12SchemaRelation::Range
            }
        );
        assert_eq!(occurrence.root, goal);
        assert_eq!(occurrence.term, d.relation);
        assert_eq!(
            occurrence.role,
            inference_engine::reasoning::LiteralRole::TargetContext
        );
        assert!(report.matching.entailed);
        assert!(report.search_steps > report.matching.steps);
        let roundtrip = serde_json::from_str::<Rdfs12SchemaOutcome<u64>>(
            &serde_json::to_string(&outcome).unwrap(),
        )
        .unwrap();
        assert_eq!(roundtrip, outcome);
    }
}
#[tokio::test]
async fn subproperty_inclusion_does_not_copy_a_superproperty_declaration() {
    for relation in ["domain", "range"] {
        let mut d = Declarations::new(relation);
        let q = d.f.iri("urn:declaration:q");
        let sp =
            d.f.iri("http://www.w3.org/2000/01/rdf-schema#subPropertyOf");
        d.f.store.inner.asserted.clear();
        d.f.store
            .inner
            .asserted
            .extend([[d.p, sp, q], [q, d.relation, d.a]]);
        assert!(matches!(
            d.decide([[d.p, d.relation, d.a]]).await,
            Rdfs12SchemaOutcome::NotEntailed { .. }
        ));
    }
}
#[tokio::test]
async fn a_present_first_candidate_does_not_hide_a_later_absent_candidate() {
    let mut d = Declarations::new("domain");
    d.f.store.inner.asserted.retain(|row| row[1] != 1);
    assert!(matches!(
        d.decide([[d.p, d.relation, d.a], [d.p, d.relation, d.b]])
            .await,
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
}
#[tokio::test]
async fn a_present_declaration_never_proves_an_unresolved_target_tail() {
    let mut d = Declarations::new("range");
    d.f.store.inner.asserted.retain(|row| row[1] != 1);
    let unknown = d.f.iri("urn:declaration:unforced-class");
    assert!(matches!(
        d.decide([[d.p, d.relation, d.a], [d.p, 1, unknown]]).await,
        Rdfs12SchemaOutcome::Unsupported { .. }
    ));
}

#[tokio::test]
async fn explicit_class_and_legacy_property_types_have_a_model_but_do_not_alias_rdf_property() {
    let mut d = Declarations::new("domain");
    let rdf_property =
        d.f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#Property");
    assert_ne!(rdf_property, d.legacy_property);
    let source = d.f.store.snapshot().await.unwrap();
    assert!(matches!(
        checker(100000)
            .check_consistency(&source, &d.f.access, 1_000_000)
            .await
            .unwrap(),
        Rdfs12SchemaConsistencyOutcome::Consistent(_)
    ));
    let goal = MemoryStore::new([[d.p, d.relation, d.b]])
        .snapshot()
        .await
        .unwrap();
    assert!(matches!(
        Rdfs12FragmentEntailment::new(declaration_support::limits(100000))
            .check(&source, &goal, &d.f.access)
            .await
            .unwrap(),
        Rdfs12FragmentOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::UnsupportedSourceSchema,
            ..
        }
    ));
}

#[tokio::test]
async fn quoted_source_declarations_do_not_count_as_asserted_pairs() {
    let mut d = Declarations::new("domain");
    let goal = [d.p, d.relation, d.b];
    let quote = d.f.quoted(goal).await;
    let data = d.f.iri("urn:declaration:data");
    d.f.store.inner.asserted.insert([d.p, data, quote]);
    assert!(matches!(
        d.decide([goal]).await,
        Rdfs12SchemaOutcome::NotEntailed {
            refutation: Rdfs12SchemaRefutation::AbsentDeclaration { .. },
            ..
        }
    ));
}

#[tokio::test]
async fn quoted_targets_and_existential_or_reserved_endpoints_never_get_a_ground_certificate() {
    for endpoint in [0, 1, 2] {
        let mut d = Declarations::new("range");
        let blank = d.f.blank(1, "target").unwrap();
        let goal = match endpoint {
            0 => [blank, d.relation, d.b],
            1 => [d.p, d.relation, blank],
            _ => [d.p, d.relation, d.class],
        };
        assert!(matches!(
            d.decide([goal]).await,
            Rdfs12SchemaOutcome::Unsupported { .. }
        ));
    }
    let mut d = Declarations::new("range");
    let quote = d.f.quoted([d.p, d.relation, d.b]).await;
    let data = d.f.iri("urn:declaration:data");
    let goal = [d.p, data, quote];
    d.f.store.inner.asserted.insert(goal);
    assert!(matches!(
        d.decide([goal]).await,
        Rdfs12SchemaOutcome::Entailed(_)
    ));
}

#[tokio::test]
async fn a_later_literal_invalidates_pending_ground_candidate_before_scratch_writes() {
    let mut d = Declarations::new("domain");
    let literal = d.f.literal("outside model");
    assert!(matches!(
        d.decide([[d.p, d.relation, d.b], [d.p, d.relation, literal]])
            .await,
        Rdfs12SchemaOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::Literal,
            ..
        }
    ));
    assert!(d.f.store.inner.inferred.is_empty());
}
