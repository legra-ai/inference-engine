//! Selected xsd:float/xsd:double values: exact identities, rounding and countermodels.
#[allow(dead_code)]
mod source_support;
use inference_engine::entailment::{
    EntailmentLimits, NumericDatatypeSelection, NumericProofOutcome, NumericProofSearch,
    NumericValueLimits, Rdfs12FragmentEntailment, Rdfs12FragmentError, Rdfs12FragmentLimits,
    Rdfs12FragmentOutcome, Rdfs12FragmentRefutation, Rdfs12FragmentRestriction,
};
use inference_engine::reasoning::{LiteralRole, ReasoningStore};
use iri_rfc3987::Iri;
use rdf_structural_model::Literal;
use source_support::{Fixture, MemoryStore};
use std::num::{NonZeroU32, NonZeroU64};
use xsd_datatypes::XsdNumericDatatype as D;

fn limits() -> EntailmentLimits {
    EntailmentLimits::new(
        NonZeroU32::new(16).unwrap(),
        NonZeroU32::new(16).unwrap(),
        NonZeroU32::new(32).unwrap(),
        NonZeroU64::new(100_000).unwrap(),
    )
}
fn values() -> NumericValueLimits {
    NumericValueLimits::new(4096, 1_000_000).unwrap()
}
fn literal(f: &mut Fixture, d: D, s: &str) -> u64 {
    let l = Literal::typed(String::new(), Iri::parse_owned(d.iri().to_owned()).unwrap()).unwrap();
    f.literal_metadata(s, l.metadata().clone())
}
async fn prove(f: &Fixture, s: &[[u64; 3]], t: &[[u64; 3]], selected: &[D]) -> NumericProofOutcome {
    let source = MemoryStore::new(s.iter().copied())
        .snapshot()
        .await
        .unwrap();
    let target = MemoryStore::new(t.iter().copied())
        .snapshot()
        .await
        .unwrap();
    NumericProofSearch::new(selected, limits(), values())
        .unwrap()
        .check(&source, &target, &f.access)
        .await
        .unwrap()
}
fn fragment() -> Rdfs12FragmentEntailment {
    let config = source_support::config();
    Rdfs12FragmentEntailment::new(Rdfs12FragmentLimits::new(
        config.traversal,
        limits(),
        config.iri_bytes,
    ))
}
async fn decide(
    f: &Fixture,
    s: &[[u64; 3]],
    t: &[[u64; 3]],
    selected: &[D],
) -> Result<Rdfs12FragmentOutcome<u64>, Rdfs12FragmentError<u64, std::io::Error>> {
    let source = MemoryStore::new(s.iter().copied())
        .snapshot()
        .await
        .unwrap();
    let target = MemoryStore::new(t.iter().copied())
        .snapshot()
        .await
        .unwrap();
    fragment()
        .check_numeric(
            &source,
            &target,
            &f.access,
            NumericDatatypeSelection::try_new(selected).unwrap(),
            values(),
        )
        .await
}
fn refuted(outcome: &Rdfs12FragmentOutcome<u64>) -> bool {
    matches!(
        outcome,
        Rdfs12FragmentOutcome::NotEntailed {
            refutation: Rdfs12FragmentRefutation::OrdinaryProjection,
            ..
        }
    )
}

#[tokio::test]
async fn signed_zeros_are_distinct_values_in_both_floating_spaces() {
    for d in [D::Float, D::Double] {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let zero = literal(&mut f, d, "0");
        let positive = literal(&mut f, d, "+0.0E5");
        let negative = literal(&mut f, d, "-0");
        let negative_spelling = literal(&mut f, d, "-0.000");
        let (s, t) = ([[a, p, zero]], [[a, p, negative]]);
        assert!(matches!(
            prove(&f, &s, &t, &[d]).await,
            NumericProofOutcome::Unsupported(_)
        ));
        assert!(refuted(&decide(&f, &s, &t, &[d]).await.unwrap()));
        assert!(matches!(
            prove(&f, &s, &[[a, p, positive]], &[d]).await,
            NumericProofOutcome::Proved(_)
        ));
        assert!(matches!(
            prove(&f, &t, &[[a, p, negative_spelling]], &[d]).await,
            NumericProofOutcome::Proved(_)
        ));
        assert!(matches!(
            decide(&f, &t, &[[a, p, negative_spelling]], &[d])
                .await
                .unwrap(),
            Rdfs12FragmentOutcome::Entailed(_)
        ));
    }
}

#[tokio::test]
async fn lexical_forms_round_to_nearest_even_at_the_selected_width() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let float_source = literal(&mut f, D::Float, "16777206.5");
    let float_same = literal(&mut f, D::Float, "16777205.5");
    let float_different = literal(&mut f, D::Float, "16777207.5");
    let double_source = literal(&mut f, D::Double, "9007199254740992.5");
    let double_same = literal(&mut f, D::Double, "9007199254740991.5");
    let double_different = literal(&mut f, D::Double, "9007199254740990.5");
    for (d, source, same, different) in [
        (D::Float, float_source, float_same, float_different),
        (D::Double, double_source, double_same, double_different),
    ] {
        assert!(matches!(
            prove(&f, &[[a, p, source]], &[[a, p, same]], &[d]).await,
            NumericProofOutcome::Proved(_)
        ));
        assert!(matches!(
            prove(&f, &[[a, p, source]], &[[a, p, different]], &[d]).await,
            NumericProofOutcome::Unsupported(_)
        ));
        assert!(refuted(
            &decide(&f, &[[a, p, source]], &[[a, p, different]], &[d])
                .await
                .unwrap()
        ));
    }
    // The float lexical form is rounded directly to binary32, not through binary64.
    let double_rounded = literal(&mut f, D::Float, "16777217");
    let exact = literal(&mut f, D::Float, "16777216");
    assert!(matches!(
        prove(&f, &[[a, p, double_rounded]], &[[a, p, exact]], &[D::Float]).await,
        NumericProofOutcome::Proved(_)
    ));
}

#[tokio::test]
async fn overflow_is_infinity_and_nan_is_one_value_identity() {
    for d in [D::Float, D::Double] {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let large = literal(&mut f, d, "1E400");
        let larger = literal(&mut f, d, "1e401");
        let infinity = literal(&mut f, d, "INF");
        let negative_infinity = literal(&mut f, d, "-INF");
        let negative_large = literal(&mut f, d, "-1E400");
        let nan = literal(&mut f, d, "NaN");
        let other_nan = literal(&mut f, d, "NaN");
        for target in [larger, infinity] {
            assert!(matches!(
                prove(&f, &[[a, p, large]], &[[a, p, target]], &[d]).await,
                NumericProofOutcome::Proved(_)
            ));
        }
        assert!(matches!(
            prove(
                &f,
                &[[a, p, negative_large]],
                &[[a, p, negative_infinity]],
                &[d]
            )
            .await,
            NumericProofOutcome::Proved(_)
        ));
        assert!(refuted(
            &decide(&f, &[[a, p, large]], &[[a, p, negative_infinity]], &[d])
                .await
                .unwrap()
        ));
        assert!(matches!(
            prove(&f, &[[a, p, nan]], &[[a, p, other_nan]], &[d]).await,
            NumericProofOutcome::Proved(_)
        ));
        assert!(refuted(
            &decide(&f, &[[a, p, nan]], &[[a, p, infinity]], &[d])
                .await
                .unwrap()
        ));
    }
}

#[tokio::test]
async fn float_double_and_decimal_value_spaces_remain_disjoint() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let float = literal(&mut f, D::Float, "1");
    let double = literal(&mut f, D::Double, "1");
    let decimal = literal(&mut f, D::Decimal, "1");
    let all = [D::Float, D::Double, D::Decimal];
    for (source, target) in [(float, double), (double, decimal), (decimal, float)] {
        assert!(matches!(
            prove(&f, &[[a, p, source]], &[[a, p, target]], &all).await,
            NumericProofOutcome::Unsupported(_)
        ));
        assert!(refuted(
            &decide(&f, &[[a, p, source]], &[[a, p, target]], &all)
                .await
                .unwrap()
        ));
    }
}

#[tokio::test]
async fn unselected_ill_typed_and_nested_literals_leave_the_fragment() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let q = f.iri("urn:q");
    let float = literal(&mut f, D::Float, "1");
    let other = literal(&mut f, D::Float, "2");
    let bad = literal(&mut f, D::Float, "1.0.0");
    let restriction = |outcome: Rdfs12FragmentOutcome<u64>| match outcome {
        Rdfs12FragmentOutcome::Unsupported {
            restriction,
            occurrence,
        } => (restriction, occurrence.role),
        other => panic!("expected an unsupported admission, got {other:?}"),
    };
    // Recognition is explicit: an unselected float literal is not a value.
    assert_eq!(
        restriction(
            decide(&f, &[[a, p, float]], &[[a, p, other]], &[D::Double])
                .await
                .unwrap()
        ),
        (Rdfs12FragmentRestriction::Literal, LiteralRole::Source)
    );
    // An ill-typed selected source makes the source unsatisfiable, never a countermodel.
    assert_eq!(
        restriction(
            decide(&f, &[[a, p, bad]], &[[a, p, other]], &[D::Float])
                .await
                .unwrap()
        ),
        (
            Rdfs12FragmentRestriction::IllTypedLiteral,
            LiteralRole::Source
        )
    );
    assert_eq!(
        restriction(
            decide(&f, &[[a, p, float]], &[[a, p, bad]], &[D::Float])
                .await
                .unwrap()
        ),
        (
            Rdfs12FragmentRestriction::IllTypedLiteral,
            LiteralRole::TargetContext
        )
    );
    let quoted = f.quoted([a, p, float]).await;
    let quoted_other = f.quoted([a, p, other]).await;
    assert_eq!(
        restriction(
            decide(&f, &[[a, q, quoted]], &[[a, q, quoted_other]], &[D::Float])
                .await
                .unwrap()
        )
        .0,
        Rdfs12FragmentRestriction::Literal
    );
    // The positive search inspects the refused operand and reports an error.
    let source = MemoryStore::new([[a, p, bad]]).snapshot().await.unwrap();
    let target = MemoryStore::new([[a, p, float]]).snapshot().await.unwrap();
    assert!(
        NumericProofSearch::new(&[D::Float], limits(), values())
            .unwrap()
            .check(&source, &target, &f.access)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn standard_target_constraints_and_failures_are_not_negative_answers() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let rdf_type = f.iri("http://www.w3.org/1999/02/22-rdf-syntax-ns#type");
    let float_class = f.iri(D::Float.iri());
    let float = literal(&mut f, D::Float, "1");
    assert!(matches!(
        decide(
            &f,
            &[[a, p, float]],
            &[[float_class, rdf_type, a]],
            &[D::Float]
        )
        .await
        .unwrap(),
        Rdfs12FragmentOutcome::NotEntailed { .. } | Rdfs12FragmentOutcome::Unsupported { .. }
    ));
    // Every selected datatype is an RDFS datatype; this must never be refuted.
    let datatype_class = f.iri("http://www.w3.org/2000/01/rdf-schema#Datatype");
    assert!(!matches!(
        decide(
            &f,
            &[[a, p, float]],
            &[[float_class, rdf_type, datatype_class]],
            &[D::Float]
        )
        .await
        .unwrap(),
        Rdfs12FragmentOutcome::NotEntailed { .. }
    ));
    let source = MemoryStore::new([[a, p, float]]).snapshot().await.unwrap();
    let target = MemoryStore::new([[a, p, float]]).snapshot().await.unwrap();
    let tight = NumericValueLimits::new(4096, 0).unwrap();
    let selection = NumericDatatypeSelection::try_new(&[D::Float]).unwrap();
    assert!(
        fragment()
            .check_numeric(&source, &target, &f.access, selection, tight)
            .await
            .is_err()
    );
    let mut failing = MemoryStore::new([[a, p, float]]);
    failing.fail_cursor = true;
    assert!(
        fragment()
            .check_numeric(
                &failing.snapshot().await.unwrap(),
                &target,
                &f.access,
                selection,
                values()
            )
            .await
            .is_err()
    );
    assert!(NumericDatatypeSelection::try_new(&[D::Long]).is_err());
    assert!(NumericProofSearch::new(&[D::Long], limits(), values()).is_err());
    assert!(f.store.inner.asserted.is_empty());
    assert!(f.store.inner.inferred.is_empty());
}
