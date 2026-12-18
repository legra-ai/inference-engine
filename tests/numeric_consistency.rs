//! Selected numeric consistency requires a model or a complete lexical witness.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, NumericValueLimits, Rdfs12FragmentLimits,
        Rdfs12NumericConsistencyOutcome, Rdfs12SchemaEntailment,
    },
    reasoning::{NumericLiteralDiagnostic, ReasoningStore},
};
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
use rdf_structural_model::Literal;
use source_support::{Fixture, config};
use std::num::{NonZeroU32, NonZeroU64};
fn checker() -> Rdfs12SchemaEntailment {
    let config = config();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            config.traversal,
            EntailmentLimits::new(
                NonZeroU32::new(32).unwrap(),
                NonZeroU32::new(32).unwrap(),
                NonZeroU32::new(64).unwrap(),
                NonZeroU64::new(100000).unwrap(),
            ),
            NonZeroU32::new(4096).unwrap(),
        ),
        config.structural,
    )
}
fn literal(f: &mut Fixture, text: &str) -> u64 {
    let l = Literal::typed(
        "",
        iri_rfc3987::Iri::parse(N::Xsd(Xd::Integer).iri())
            .unwrap()
            .into(),
    )
    .unwrap();
    f.literal_metadata(text, l.metadata().clone())
}
#[tokio::test]
async fn selected_integer_subclass_decimal_has_a_model_without_inventing_the_edge() {
    let mut f = Fixture::new();
    let i = f.iri(N::Xsd(Xd::Integer).iri());
    let d = f.iri(N::Xsd(Xd::Decimal).iri());
    f.store.inner.asserted.insert([i, 2, d]);
    let source = f.store.snapshot().await.unwrap();
    assert!(matches!(
        checker()
            .check_numeric_consistency(
                &source,
                &f.access,
                &[N::Xsd(Xd::Integer), N::Xsd(Xd::Decimal)],
                NumericValueLimits::new(32768, 1000000).unwrap()
            )
            .await
            .unwrap(),
        Rdfs12NumericConsistencyOutcome::Consistent { .. }
    ));
    assert!(f.store.inner.inferred.is_empty());
    f.store.inner.asserted.insert([d, 2, i]);
    let source = f.store.snapshot().await.unwrap();
    assert!(matches!(
        checker()
            .check_numeric_consistency(
                &source,
                &f.access,
                &[N::Xsd(Xd::Integer), N::Xsd(Xd::Decimal)],
                NumericValueLimits::new(32768, 1000000).unwrap()
            )
            .await
            .unwrap(),
        Rdfs12NumericConsistencyOutcome::Unsupported { .. }
    ));
}
#[tokio::test]
async fn selected_invalid_lexical_is_inconsistent_but_unselected_integer_is_opaque() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let bad = literal(&mut f, "flargh");
    let nested = f.quoted([a, p, bad]).await;
    f.store.inner.asserted.insert([a, p, nested]);
    let source = f.store.snapshot().await.unwrap();
    for selected in [&[][..], &[N::Xsd(Xd::Integer)][..]] {
        let result = checker()
            .check_numeric_consistency(
                &source,
                &f.access,
                selected,
                NumericValueLimits::new(32768, 1000000).unwrap(),
            )
            .await
            .unwrap();
        if selected.is_empty() {
            assert!(matches!(
                result,
                Rdfs12NumericConsistencyOutcome::Consistent { .. }
            ));
        } else {
            let Rdfs12NumericConsistencyOutcome::Inconsistent {
                diagnostic: NumericLiteralDiagnostic::SelectedLexical { occurrence, .. },
                ..
            } = result
            else {
                panic!("numeric lexical witness")
            };
            assert_eq!(occurrence.literal, bad);
            assert_eq!(occurrence.root, [a, p, nested]);
        }
    }
}
#[tokio::test]
async fn source_eof_and_budgets_invalidate_a_pending_numeric_diagnostic() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let bad = literal(&mut f, "flargh");
    f.store.inner.asserted.insert([a, p, bad]);
    f.store.inner.fail_cursor = true;
    let source = f.store.snapshot().await.unwrap();
    assert!(
        checker()
            .check_numeric_consistency(
                &source,
                &f.access,
                &[N::Xsd(Xd::Integer)],
                NumericValueLimits::new(32768, 1000000).unwrap()
            )
            .await
            .is_err()
    );
    f.store.inner.fail_cursor = false;
    let source = f.store.snapshot().await.unwrap();
    assert!(
        checker()
            .check_numeric_consistency(
                &source,
                &f.access,
                &[N::Xsd(Xd::Integer)],
                NumericValueLimits::new(32768, 2).unwrap()
            )
            .await
            .is_err()
    );
}
