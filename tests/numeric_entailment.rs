//! Selected value operations preserve RDF terms and one consistent target binding.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, NumericProofOutcome, NumericProofSearch, NumericValueLimits,
        SimpleEntailment,
    },
    reasoning::ReasoningStore,
};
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
        NonZeroU64::new(10000).unwrap(),
    )
}
fn literal(f: &mut Fixture, d: D, s: &str) -> u64 {
    let l = Literal::typed(String::new(), Iri::parse_owned(d.iri().to_owned()).unwrap()).unwrap();
    f.literal_metadata(s, l.metadata().clone())
}
fn search(selected: &[D]) -> NumericProofSearch {
    NumericProofSearch::new(
        selected,
        limits(),
        NumericValueLimits::new(32768, 1_000_000).unwrap(),
    )
    .unwrap()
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
    search(selected)
        .check(&source, &target, &f.access)
        .await
        .unwrap()
}
#[tokio::test]
async fn integer_decimal_equivalence_requires_explicit_recognition_and_preserves_assertions() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let one = literal(&mut f, D::Integer, "+001");
    let decimal = literal(&mut f, D::Decimal, "1.00");
    let source = MemoryStore::new([[a, p, one]]).snapshot().await.unwrap();
    let target = MemoryStore::new([[a, p, decimal]])
        .snapshot()
        .await
        .unwrap();
    assert!(
        !SimpleEntailment::new(limits())
            .check(&source, &target, &f.access)
            .await
            .unwrap()
            .entailed
    );
    assert!(matches!(
        prove(
            &f,
            &[[a, p, one]],
            &[[a, p, decimal]],
            &[D::Integer, D::Decimal]
        )
        .await,
        NumericProofOutcome::Proved(_)
    ));
    assert!(matches!(
        prove(&f, &[[a, p, one]], &[[a, p, decimal]], &[D::Integer]).await,
        NumericProofOutcome::Unsupported(_)
    ));
    assert_ne!(one, decimal);
    assert!(f.store.inner.asserted.is_empty());
    assert!(f.store.inner.inferred.is_empty());
}
#[tokio::test]
async fn target_blank_bindings_use_one_numeric_value_across_all_triples() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let b = f.iri("urn:b");
    let p = f.iri("urn:p");
    let one = literal(&mut f, D::Integer, "01");
    let decimal = literal(&mut f, D::Decimal, "1.0");
    let two = literal(&mut f, D::Decimal, "2.0");
    let x = f.blank(1, "x").unwrap();
    assert!(matches!(
        prove(
            &f,
            &[[a, p, one], [b, p, decimal]],
            &[[a, p, x], [b, p, x]],
            &[D::Integer, D::Decimal]
        )
        .await,
        NumericProofOutcome::Proved(_)
    ));
    assert!(matches!(
        prove(
            &f,
            &[[a, p, one], [b, p, two]],
            &[[a, p, x], [b, p, x]],
            &[D::Integer, D::Decimal]
        )
        .await,
        NumericProofOutcome::Unsupported(_)
    ));
}
#[tokio::test]
async fn numeric_values_inside_triple_terms_do_not_assert_their_contents() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let q = f.iri("urn:q");
    let one = literal(&mut f, D::Integer, "01");
    let decimal = literal(&mut f, D::Decimal, "1.0");
    let s = f.quoted([a, p, one]).await;
    let t = f.quoted([a, p, decimal]).await;
    assert!(matches!(
        prove(&f, &[[a, q, s]], &[[a, q, t]], &[D::Integer, D::Decimal]).await,
        NumericProofOutcome::Proved(_)
    ));
    assert!(matches!(
        prove(
            &f,
            &[[a, q, s]],
            &[[a, p, decimal]],
            &[D::Integer, D::Decimal]
        )
        .await,
        NumericProofOutcome::Unsupported(_)
    ));
}
#[tokio::test]
async fn numeric_byte_work_and_cursor_failures_remain_errors() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let one = literal(&mut f, D::Integer, "01");
    let decimal = literal(&mut f, D::Decimal, "1.0");
    let two = literal(&mut f, D::Decimal, "2.0");
    let source = MemoryStore::new([[a, p, one]]).snapshot().await.unwrap();
    let target = MemoryStore::new([[a, p, decimal]])
        .snapshot()
        .await
        .unwrap();
    let engine = NumericProofSearch::new(
        &[D::Integer, D::Decimal],
        limits(),
        NumericValueLimits::new(10, 0).unwrap(),
    )
    .unwrap();
    assert!(engine.check(&source, &target, &f.access).await.is_err());
    let small = EntailmentLimits::new(
        NonZeroU32::new(16).unwrap(),
        NonZeroU32::new(16).unwrap(),
        NonZeroU32::new(32).unwrap(),
        NonZeroU64::new(16).unwrap(),
    );
    assert!(
        NumericProofSearch::new(
            &[D::Integer, D::Decimal],
            small,
            NumericValueLimits::new(10, 100).unwrap()
        )
        .unwrap()
        .check(&source, &target, &f.access)
        .await
        .is_err()
    );
    let mut failing = MemoryStore::new([[a, p, one]]);
    failing.fail_cursor = true;
    let target = MemoryStore::new([[a, p, two]]).snapshot().await.unwrap();
    assert!(
        search(&[D::Integer, D::Decimal])
            .check(&failing.snapshot().await.unwrap(), &target, &f.access)
            .await
            .is_err()
    );
    assert!(
        search(&[D::Integer, D::Decimal])
            .check(&source, &target, &f.access)
            .await
            .is_ok()
    );
    assert!(
        NumericProofSearch::new(
            &[D::Float],
            limits(),
            NumericValueLimits::new(10, 10).unwrap()
        )
        .is_err()
    );
}

#[tokio::test]
async fn numeric_matching_keeps_precision_and_does_not_reset_bytes_on_backtracking() {
    let mut f = Fixture::new();
    let a = f.iri("urn:precise:a");
    let p = f.iri("urn:precise:p");
    let exact = literal(&mut f, D::Integer, "9007199254740993");
    let same = literal(&mut f, D::Decimal, "9007199254740993.0");
    let nearby = literal(&mut f, D::Decimal, "9007199254740992.0");
    assert!(matches!(
        prove(
            &f,
            &[[a, p, exact]],
            &[[a, p, same]],
            &[D::Integer, D::Decimal]
        )
        .await,
        NumericProofOutcome::Proved(_)
    ));
    assert!(matches!(
        prove(
            &f,
            &[[a, p, exact]],
            &[[a, p, nearby]],
            &[D::Integer, D::Decimal]
        )
        .await,
        NumericProofOutcome::Unsupported(_)
    ));
    let mut f = Fixture::new();
    let a = f.iri("urn:backtrack:a");
    let p = f.iri("urn:backtrack:p");
    let wrong = literal(&mut f, D::Integer, "2");
    let correct = literal(&mut f, D::Integer, "01");
    let target = literal(&mut f, D::Decimal, "1.0");
    let source = MemoryStore::new([[a, p, wrong], [a, p, correct]])
        .snapshot()
        .await
        .unwrap();
    let goal = MemoryStore::new([[a, p, target]]).snapshot().await.unwrap();
    assert!(matches!(
        search(&[D::Integer, D::Decimal])
            .check(&source, &goal, &f.access)
            .await
            .unwrap(),
        NumericProofOutcome::Proved(_)
    ));
    let tight = NumericProofSearch::new(
        &[D::Integer, D::Decimal],
        limits(),
        NumericValueLimits::new(64, 4).unwrap(),
    )
    .unwrap();
    assert!(tight.check(&source, &goal, &f.access).await.is_err());
    fn send<T: Send>(_: T) {}
    send(tight.check(&source, &goal, &f.access));
}
