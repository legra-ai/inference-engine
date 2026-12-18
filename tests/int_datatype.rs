//! Selected xsd:int: a derived integer type sharing integer/decimal value identities.
#[allow(dead_code)]
mod selection_support;
use selection_support::selection;
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, NumericProofOutcome, NumericProofSearch, NumericValueLimits,
        Rdfs12FragmentEntailment, Rdfs12FragmentLimits, Rdfs12FragmentOutcome,
        Rdfs12FragmentRefutation, Rdfs12FragmentRestriction, Rdfs12NumericConsistencyOutcome,
        Rdfs12SchemaEntailment,
    },
    reasoning::{
        NumericLiteralDiagnostic, NumericSourceDiagnostic, Rdfs12NumericSource,
        Rdfs12NumericSourceOutcome, ReasoningStore,
    },
};
use iri_rfc3987::Iri;
use rdf_reasoning::XsdDatatype as D;
use rdf_reasoning::{RdfMappedDatatype as M, RdfSelectedDatatypeConflictId as C};
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
use rdf_structural_model::Literal;
use source_support::{Fixture, MemoryStore, config};
use std::num::{NonZeroU32, NonZeroU64};

const TYPE: u64 = 1;
const SUBCLASS: u64 = 2;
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
fn literal(f: &mut Fixture, iri: &str, s: &str) -> u64 {
    let l = Literal::typed(String::new(), Iri::parse_owned(iri.to_owned()).unwrap()).unwrap();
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
    NumericProofSearch::new(selection(selected), limits(), values())
        .check(&source, &target, &f.access)
        .await
        .unwrap()
}
async fn decide(
    f: &Fixture,
    s: &[[u64; 3]],
    t: &[[u64; 3]],
    selected: &[D],
) -> Rdfs12FragmentOutcome<u64> {
    let source = MemoryStore::new(s.iter().copied())
        .snapshot()
        .await
        .unwrap();
    let target = MemoryStore::new(t.iter().copied())
        .snapshot()
        .await
        .unwrap();
    let config = config();
    Rdfs12FragmentEntailment::new(Rdfs12FragmentLimits::new(
        config.traversal,
        limits(),
        config.iri_bytes,
    ))
    .check_numeric(&source, &target, &f.access, selection(selected), values())
    .await
    .unwrap()
}
async fn consistency(f: &mut Fixture, selected: &[N]) -> Rdfs12NumericConsistencyOutcome<u64> {
    let graph = f.store.snapshot().await.unwrap();
    let config = config();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(config.traversal, limits(), config.iri_bytes),
        config.structural,
    )
    .check_numeric_consistency(&graph, &f.access, selected, values())
    .await
    .unwrap()
}
fn source(selected: &[N]) -> Rdfs12NumericSource {
    Rdfs12NumericSource::new(
        selected,
        config(),
        values(),
        NonZeroU64::new(1_000_000).unwrap(),
    )
}

#[tokio::test]
async fn int_values_are_integer_and_decimal_values() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let int = literal(&mut f, D::Int.iri(), "+003");
    let integer = literal(&mut f, D::Integer.iri(), "3");
    let decimal = literal(&mut f, D::Decimal.iri(), "3.00");
    let float = literal(&mut f, D::Float.iri(), "3");
    let all = [D::Int, D::Integer, D::Decimal, D::Float];
    for other in [integer, decimal] {
        assert!(matches!(
            prove(&f, &[[a, p, int]], &[[a, p, other]], &all).await,
            NumericProofOutcome::Proved(_)
        ));
        assert!(matches!(
            prove(&f, &[[a, p, other]], &[[a, p, int]], &all).await,
            NumericProofOutcome::Proved(_)
        ));
    }
    // Float is a distinct primitive space; the countermodel keeps them apart.
    assert!(matches!(
        decide(&f, &[[a, p, int]], &[[a, p, float]], &all).await,
        Rdfs12FragmentOutcome::NotEntailed {
            refutation: Rdfs12FragmentRefutation::OrdinaryProjection,
            ..
        }
    ));
    // Unselected, xsd:int has no value operation and its term stays opaque.
    assert!(matches!(
        prove(&f, &[[a, p, int]], &[[a, p, integer]], &[D::Integer]).await,
        NumericProofOutcome::Unsupported(_)
    ));
}

#[tokio::test]
async fn whitespace_and_out_of_range_int_forms_are_ill_typed() {
    for text in [" 3 ", "3 ", "\t3", "3.0", "", "2147483648", "-2147483649"] {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let bad = literal(&mut f, D::Int.iri(), text);
        f.store.inner.asserted.insert([a, p, bad]);
        let Rdfs12NumericConsistencyOutcome::Inconsistent {
            diagnostic:
                NumericLiteralDiagnostic::SelectedLexical {
                    rule, occurrence, ..
                },
            ..
        } = consistency(&mut f, &[N::Xsd(Xd::Int)]).await
        else {
            panic!("{text:?} lexical witness")
        };
        assert_eq!((rule, occurrence.literal), (N::Xsd(Xd::Int), bad));
        // The same term is opaque when only xsd:integer is selected.
        assert!(matches!(
            consistency(&mut f, &[N::Xsd(Xd::Integer)]).await,
            Rdfs12NumericConsistencyOutcome::Consistent { .. }
        ));
        assert!(matches!(
            source(&[N::Xsd(Xd::Int)])
                .run(&mut f.store, &f.access)
                .await
                .unwrap(),
            Rdfs12NumericSourceOutcome::Conflicting {
                diagnostic: NumericSourceDiagnostic::Literal(
                    NumericLiteralDiagnostic::SelectedLexical {
                        rule: N::Xsd(Xd::Int),
                        ..
                    }
                ),
                ..
            }
        ));
        // A target-side ill-typed form is unsatisfiable; it is never a countermodel.
        let good = literal(&mut f, D::Int.iri(), "3");
        assert!(matches!(
            decide(&f, &[[a, p, good]], &[[a, p, bad]], &[D::Int]).await,
            Rdfs12FragmentOutcome::Unsupported {
                restriction: Rdfs12FragmentRestriction::IllTypedLiteral,
                ..
            }
        ));
    }
}

#[tokio::test]
async fn int_bounds_and_derivation_edges_have_a_selected_model() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let int = f.iri(D::Int.iri());
    let integer = f.iri(D::Integer.iri());
    let decimal = f.iri(D::Decimal.iri());
    for text in ["2147483647", "-2147483648", "+0", "-0", "007"] {
        let l = literal(&mut f, D::Int.iri(), text);
        f.store.inner.asserted.insert([a, p, l]);
    }
    f.store.inner.asserted.extend([
        [int, SUBCLASS, integer],
        [int, SUBCLASS, decimal],
        [int, SUBCLASS, int],
    ]);
    let result = consistency(
        &mut f,
        &[N::Xsd(Xd::Int), N::Xsd(Xd::Integer), N::Xsd(Xd::Decimal)],
    )
    .await;
    assert!(
        matches!(result, Rdfs12NumericConsistencyOutcome::Consistent { .. }),
        "{result:?}"
    );
    // The reverse derivation edge is outside the model theorem.
    f.store.inner.asserted.insert([integer, SUBCLASS, int]);
    assert!(matches!(
        consistency(
            &mut f,
            &[N::Xsd(Xd::Int), N::Xsd(Xd::Integer), N::Xsd(Xd::Decimal)]
        )
        .await,
        Rdfs12NumericConsistencyOutcome::Unsupported { .. }
    ));
}

#[tokio::test]
async fn int_typed_members_conflict_with_floating_and_string_ranges() {
    for (range, expected) in [
        (
            D::Float.iri(),
            C::try_new(N::Xsd(Xd::Int), M::Selected(N::Xsd(Xd::Float))).unwrap(),
        ),
        (
            D::Double.iri(),
            C::try_new(N::Xsd(Xd::Int), M::Selected(N::Xsd(Xd::Double))).unwrap(),
        ),
        (
            rdf_reasoning::Rdf12Datatype::String.iri(),
            C::try_new(
                N::Xsd(Xd::Int),
                M::Default(rdf_reasoning::Rdf12Datatype::String),
            )
            .unwrap(),
        ),
    ] {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let rdfs_range = f.iri("http://www.w3.org/2000/01/rdf-schema#range");
        let range_class = f.iri(range);
        let l = literal(&mut f, D::Int.iri(), "3");
        f.store
            .inner
            .asserted
            .extend([[a, p, l], [p, rdfs_range, range_class]]);
        let result = source(&[N::Xsd(Xd::Int), N::Xsd(Xd::Float), N::Xsd(Xd::Double)])
            .run(&mut f.store, &f.access)
            .await
            .unwrap();
        let Rdfs12NumericSourceOutcome::Conflicting {
            diagnostic: NumericSourceDiagnostic::Datatype(witness),
            ..
        } = result
        else {
            panic!("{range}: {result:?}")
        };
        assert_eq!((witness.id, witness.member), (expected, l));
    }
    // Integer and decimal ranges overlap the int space: prepared, typed, no witness.
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let rdfs_range = f.iri("http://www.w3.org/2000/01/rdf-schema#range");
    let integer = f.iri(D::Integer.iri());
    let int = f.iri(D::Int.iri());
    let l = literal(&mut f, D::Int.iri(), "3");
    f.store
        .inner
        .asserted
        .extend([[a, p, l], [p, rdfs_range, integer]]);
    let result = source(&[N::Xsd(Xd::Int), N::Xsd(Xd::Integer), N::Xsd(Xd::Decimal)])
        .run(&mut f.store, &f.access)
        .await
        .unwrap();
    assert!(
        matches!(result, Rdfs12NumericSourceOutcome::Prepared(_)),
        "{result:?}"
    );
    assert!(f.store.contains(&[l, TYPE, int]).await.unwrap());
}
