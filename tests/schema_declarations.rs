//! Domain/range declarations are intensional relations, not all valid inclusions.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12FragmentLimits, Rdfs12SchemaEntailment, Rdfs12SchemaOutcome,
        Rdfs12SchemaRefutation, Rdfs12SchemaRelation,
    },
    reasoning::{ReasoningStore, RunLimits},
};
use source_support::{Fixture, MemoryStore};
use std::num::{NonZeroU32, NonZeroU64};

fn checker(steps: u64) -> Rdfs12SchemaEntailment {
    let u = |v| NonZeroU32::new(v).unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    let config = source_support::config();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            config.traversal,
            EntailmentLimits::new(u(32), u(32), u(128), n(steps)),
            config.iri_bytes,
        ),
        RunLimits::new(u(32), n(3000), n(1000000)),
    )
}
struct Declarations {
    f: Fixture,
    p: u64,
    a: u64,
    b: u64,
    relation: u64,
    class: u64,
    legacy_property: u64,
}
impl Declarations {
    fn new(relation: &str) -> Self {
        let mut f = Fixture::new();
        let p = f.iri("urn:declaration:p");
        let a = f.iri("urn:declaration:A");
        let b = f.iri("urn:declaration:B");
        let relation = f.iri(&format!("http://www.w3.org/2000/01/rdf-schema#{relation}"));
        let class = f.iri("http://www.w3.org/2000/01/rdf-schema#Class");
        let legacy_property = f.iri("http://www.w3.org/2000/01/rdf-schema#Property");
        f.store.inner.asserted.extend([
            [a, 1, class],
            [a, 2, b],
            [b, 1, class],
            [p, 1, legacy_property],
            [p, relation, a],
        ]);
        Self {
            f,
            p,
            a,
            b,
            relation,
            class,
            legacy_property,
        }
    }
    async fn decide(
        &mut self,
        rows: impl IntoIterator<Item = [u64; 3]>,
    ) -> Rdfs12SchemaOutcome<u64> {
        let source = self.f.store.snapshot().await.unwrap();
        let target = MemoryStore::new(rows).snapshot().await.unwrap();
        checker(100000)
            .run(&source, &mut self.f.store, &target, &self.f.access)
            .await
            .unwrap()
    }
}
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
