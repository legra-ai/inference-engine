//! Source-only composition never promotes failed attempts or target context.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::NumericValueLimits,
    reasoning::{
        NumericSourceDiagnostic, Rdfs12NumericSource, Rdfs12NumericSourceOutcome, ReasoningStore,
    },
};
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
use rdf_structural_model::Literal;
use source_support::{Fixture, config};
use std::num::NonZeroU64;
fn engine(selected: &[N]) -> Rdfs12NumericSource {
    Rdfs12NumericSource::new(
        selected,
        config(),
        NumericValueLimits::new(32768, 1000000).unwrap(),
        NonZeroU64::new(1000000).unwrap(),
    )
}
#[tokio::test]
async fn selected_numeric_and_default_ranges_yield_exact_same_member_conflicts() {
    for numeric_object in [false, true] {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let range = f.iri("http://www.w3.org/2000/01/rdf-schema#range");
        let integer = f.iri(N::Xsd(Xd::Integer).iri());
        let string = f.iri("http://www.w3.org/2001/XMLSchema#string");
        let literal = if numeric_object {
            let l = Literal::typed(
                "",
                iri_rfc3987::Iri::parse(N::Xsd(Xd::Integer).iri())
                    .unwrap()
                    .into(),
            )
            .unwrap();
            f.literal_metadata("25", l.metadata().clone())
        } else {
            f.literal("25")
        };
        f.store.inner.asserted.extend([
            [a, p, literal],
            [p, range, if numeric_object { string } else { integer }],
        ]);
        let result = engine(&[N::Xsd(Xd::Integer)])
            .run(&mut f.store, &f.access)
            .await
            .unwrap();
        let Rdfs12NumericSourceOutcome::Conflicting {
            diagnostic: NumericSourceDiagnostic::Datatype(witness),
            ..
        } = result
        else {
            panic!("source-only numeric disjointness")
        };
        assert_eq!(witness.member, literal);
        assert_eq!(
            witness.premises,
            [[literal, 1, integer], [literal, 1, string]]
        );
        assert_eq!(f.store.inner.asserted.len(), 2);
    }
}
#[tokio::test]
async fn invalid_lexical_and_late_eof_are_not_successful_preparation() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let l = Literal::typed(
        "",
        iri_rfc3987::Iri::parse(N::Xsd(Xd::Integer).iri())
            .unwrap()
            .into(),
    )
    .unwrap();
    let literal = f.literal_metadata("flargh", l.metadata().clone());
    f.store.inner.asserted.insert([a, p, literal]);
    let result = engine(&[N::Xsd(Xd::Integer)])
        .run(&mut f.store, &f.access)
        .await
        .unwrap();
    assert!(matches!(
        result,
        Rdfs12NumericSourceOutcome::Conflicting {
            diagnostic: NumericSourceDiagnostic::Literal(_),
            ..
        }
    ));
    assert!(f.store.inner.inferred.is_empty());
    f.store.inner.fail_cursor = true;
    assert!(
        engine(&[N::Xsd(Xd::Integer)])
            .run(&mut f.store, &f.access)
            .await
            .is_err()
    );
}
#[tokio::test]
async fn numeric_value_space_inclusion_does_not_add_a_subclass_edge() {
    let mut f = Fixture::new();
    let integer = f.iri(N::Xsd(Xd::Integer).iri());
    let decimal = f.iri(N::Xsd(Xd::Decimal).iri());
    assert!(matches!(
        engine(&[N::Xsd(Xd::Integer), N::Xsd(Xd::Decimal)])
            .run(&mut f.store, &f.access)
            .await
            .unwrap(),
        Rdfs12NumericSourceOutcome::Prepared(_)
    ));
    assert!(!f.store.contains(&[integer, 2, decimal]).await.unwrap());
    assert!(!f.store.contains(&[decimal, 2, integer]).await.unwrap());
}
