//! Reification descriptions do not identify resources or assert described statements.
#[allow(dead_code)]
mod schema_fault_support;
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12FragmentEntailment, Rdfs12FragmentLimits, Rdfs12FragmentOutcome,
        Rdfs12FragmentRestriction, Rdfs12SchemaConsistencyOutcome, Rdfs12SchemaEntailment,
        Rdfs12SchemaOutcome,
    },
    reasoning::{OccurrenceError, ReasoningStore, RunLimits},
};
use source_support::{Fixture, MemoryStore};
use std::num::{NonZeroU32, NonZeroU64};

fn limits() -> Rdfs12FragmentLimits {
    let config = source_support::config();
    let u = |n| NonZeroU32::new(n).unwrap();
    Rdfs12FragmentLimits::new(
        config.traversal,
        EntailmentLimits::new(u(32), u(32), u(128), NonZeroU64::new(100000).unwrap()),
        config.iri_bytes,
    )
}
fn checker() -> Rdfs12SchemaEntailment {
    Rdfs12SchemaEntailment::new(
        limits(),
        RunLimits::new(
            NonZeroU32::new(32).unwrap(),
            NonZeroU64::new(3000).unwrap(),
            NonZeroU64::new(1000000).unwrap(),
        ),
    )
}
struct Descriptions {
    f: Fixture,
    first: u64,
    second: u64,
    property: u64,
    value: u64,
    subject: u64,
    predicate: u64,
    object: u64,
}
impl Descriptions {
    fn new() -> Self {
        let mut f = Fixture::new();
        let first = f.iri("urn:reification:first");
        let second = f.iri("urn:reification:second");
        let property = f.iri("urn:reification:property");
        let value = f.iri("urn:reification:value");
        let subject = f.iri("urn:reification:subject");
        let predicate = f.iri("urn:reification:predicate");
        let object = f.iri("urn:reification:object");
        let statement = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement");
        let s = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#subject");
        let p = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#predicate");
        let o = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#object");
        for node in [first, second] {
            f.store.inner.asserted.extend([
                [node, 1, statement],
                [node, s, subject],
                [node, p, predicate],
                [node, o, object],
            ]);
        }
        f.store.inner.asserted.insert([first, property, value]);
        Self {
            f,
            first,
            second,
            property,
            value,
            subject,
            predicate,
            object,
        }
    }
    async fn decide(&mut self, goal: [u64; 3]) -> Rdfs12SchemaOutcome<u64> {
        let source = self.f.store.snapshot().await.unwrap();
        let target = MemoryStore::new([goal]).snapshot().await.unwrap();
        checker()
            .run(&source, &mut self.f.store, &target, &self.f.access)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn identical_reification_fields_do_not_copy_an_ordinary_property_between_resources() {
    let mut d = Descriptions::new();
    assert!(matches!(
        d.decide([d.second, d.property, d.value]).await,
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
}

#[tokio::test]
async fn reification_does_not_assert_the_described_triple() {
    let mut d = Descriptions::new();
    assert!(matches!(
        d.decide([d.subject, d.predicate, d.object]).await,
        Rdfs12SchemaOutcome::NotEntailed { .. }
    ));
    assert!(
        !d.f.store
            .inner
            .inferred
            .contains(&[d.subject, d.predicate, d.object])
    );
}

#[tokio::test]
async fn an_actual_ordinary_assertion_is_positive_and_descriptions_are_consistent() {
    let mut d = Descriptions::new();
    let source = d.f.store.snapshot().await.unwrap();
    let Rdfs12SchemaConsistencyOutcome::Consistent(report) = checker()
        .check_consistency(&source, &d.f.access, 1_000_000)
        .await
        .unwrap()
    else {
        panic!("literal-free reification data has the standard completion");
    };
    assert_eq!(report.source_occurrences, 27);
    d.f.store
        .inner
        .asserted
        .insert([d.second, d.property, d.value]);
    assert!(matches!(
        d.decide([d.second, d.property, d.value]).await,
        Rdfs12SchemaOutcome::Entailed(_)
    ));
}

#[tokio::test]
async fn the_selective_property_fragment_keeps_its_stricter_source_guard() {
    let mut d = Descriptions::new();
    let source = d.f.store.snapshot().await.unwrap();
    let target = MemoryStore::new([[d.second, d.property, d.value]])
        .snapshot()
        .await
        .unwrap();
    assert!(matches!(
        Rdfs12FragmentEntailment::new(limits())
            .check(&source, &target, &d.f.access)
            .await
            .unwrap(),
        Rdfs12FragmentOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::UnsupportedSourceSchema,
            ..
        }
    ));
}

#[tokio::test]
async fn reifies_and_proposition_membership_are_not_legacy_statement_description_fields() {
    for membership in [false, true] {
        let mut d = Descriptions::new();
        let p = if membership {
            1
        } else {
            d.f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#reifies")
        };
        let o = if membership {
            d.f.iri("http://www.w3.org/2000/01/rdf-schema#Proposition")
        } else {
            d.value
        };
        d.f.store.inner.asserted.insert([d.first, p, o]);
        assert!(matches!(
            d.decide([d.second, d.property, d.value]).await,
            Rdfs12SchemaOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::UnsupportedSourceSchema,
                ..
            }
        ));
    }
}

#[tokio::test]
async fn root_and_quoted_literals_in_description_fields_keep_the_literal_free_guard() {
    for nested in [false, true] {
        let mut d = Descriptions::new();
        let p = d.f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#object");
        let literal = d.f.literal("excluded reification value");
        let object = if nested {
            d.f.quoted([d.subject, d.predicate, literal]).await
        } else {
            literal
        };
        d.f.store.inner.asserted.insert([d.second, p, object]);
        assert!(matches!(
            d.decide([d.second, d.property, d.value]).await,
            Rdfs12SchemaOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::Literal,
                ..
            }
        ));
    }
}

#[tokio::test]
async fn describing_resources_can_be_scoped_blank_nodes() {
    let mut f = Fixture::new();
    let blank = f.blank(0, "description").unwrap();
    let statement = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#Statement");
    let field = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#subject");
    let subject = f.iri("urn:described:subject");
    f.store
        .inner
        .asserted
        .extend([[blank, 1, statement], [blank, field, subject]]);
    let source = f.store.snapshot().await.unwrap();
    assert!(matches!(
        checker()
            .check_consistency(&source, &f.access, 1_000_000)
            .await
            .unwrap(),
        Rdfs12SchemaConsistencyOutcome::Consistent(_)
    ));
}

#[tokio::test]
async fn late_source_eof_failure_or_cancellation_invalidates_the_description_model() {
    for cancel in [false, true] {
        let mut d = Descriptions::new();
        let source = schema_fault_support::Graph::new(
            d.f.store.snapshot().await.unwrap(),
            1,
            !cancel,
            cancel.then(|| d.f.store.inner.cancel_signal.as_ref().unwrap().clone()),
        );
        let target = MemoryStore::new([[d.second, d.property, d.value]])
            .snapshot()
            .await
            .unwrap();
        let result = checker()
            .run(&source, &mut d.f.store, &target, &d.f.access)
            .await;
        assert!(matches!(
            result,
            Err(
                inference_engine::entailment::Rdfs12FragmentError::Traversal(
                    OccurrenceError::Storage(_) | OccurrenceError::Cancelled
                )
            ) | Err(inference_engine::entailment::Rdfs12FragmentError::Cancelled)
        ));
        assert!(d.f.store.inner.inferred.is_empty());
    }
}
