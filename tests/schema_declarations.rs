//! Domain/range declarations are intensional relations, not all valid inclusions.
#[allow(dead_code)]
mod declaration_support;
#[allow(dead_code)]
mod source_support;
use declaration_support::Declarations;
use inference_engine::entailment::{
    Rdfs12SchemaOutcome, Rdfs12SchemaRefutation, Rdfs12SchemaRelation,
};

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
