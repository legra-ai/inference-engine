//! RDF-regime decisions under extended datatype maps.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, NumericValueLimits, Rdf12Entailment, Rdf12EntailmentConfig,
        Rdf12EntailmentOutcome, Rdf12Refutation, Rdf12Restriction, Rdf12SelectedMap,
    },
    reasoning::{LiteralRuleSelection, Rdf12SourceDiagnostic, ReasoningStore},
};
use iri_rfc3987::Iri;
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as D};
use rdf_structural_model::Literal;
use source_support::{Diagnostics, Fixture, MemoryStore, config};
use std::num::{NonZeroU32, NonZeroU64};

const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

fn settings() -> Rdf12EntailmentConfig {
    let source = config();
    Rdf12EntailmentConfig {
        axioms: source.axioms,
        traversal: source.traversal,
        inspection: source.inspection,
        literals: source.literals,
        properties: NonZeroU64::new(3000).unwrap(),
        conflicts: source.conflicts,
        search: EntailmentLimits::new(
            NonZeroU32::new(64).unwrap(),
            NonZeroU32::new(64).unwrap(),
            NonZeroU32::new(256).unwrap(),
            NonZeroU64::new(1_000_000).unwrap(),
        ),
        iri_bytes: source.iri_bytes,
    }
}
fn map(selected: &[N]) -> Rdf12SelectedMap {
    Rdf12SelectedMap::new(
        LiteralRuleSelection::new(selected),
        NumericValueLimits::new(4096, 1_000_000).unwrap(),
        NonZeroU64::new(1_000_000).unwrap(),
    )
}
fn typed(f: &mut Fixture, iri: &str, lexical: &str) -> u64 {
    let l = Literal::typed(String::new(), Iri::parse_owned(iri.to_owned()).unwrap()).unwrap();
    f.literal_metadata(lexical, l.metadata().clone())
}
async fn decide(
    f: &mut Fixture,
    selected: &[N],
    source: impl IntoIterator<Item = [u64; 3]>,
    target: impl IntoIterator<Item = [u64; 3]>,
) -> (Rdf12EntailmentOutcome<u64>, Diagnostics) {
    f.store.inner.asserted.extend(source);
    let target = MemoryStore::new(target).snapshot().await.unwrap();
    let mut diagnostics = Diagnostics::default();
    let outcome = Rdf12Entailment::new(settings())
        .with_selected(map(selected))
        .run(&mut f.store, &target, &f.access, &mut diagnostics)
        .await
        .unwrap();
    (outcome, diagnostics)
}
fn entailed(outcome: &Rdf12EntailmentOutcome<u64>) -> Option<bool> {
    match outcome {
        Rdf12EntailmentOutcome::Entailed(_) => Some(true),
        Rdf12EntailmentOutcome::NotEntailed {
            refutation: Rdf12Refutation::CanonicalModel,
            ..
        } => Some(false),
        _ => None,
    }
}

#[tokio::test]
async fn literal_values_decide_entailment_in_both_directions() {
    let json = N::Json;
    for (sd, s, td, t, selected, same) in [
        (
            N::Xsd(D::Byte),
            "01",
            N::Xsd(D::Integer),
            "1",
            vec![N::Xsd(D::Byte), N::Xsd(D::Integer)],
            true,
        ),
        (
            N::Xsd(D::Float),
            "0",
            N::Xsd(D::Float),
            "-0",
            vec![N::Xsd(D::Float)],
            false,
        ),
        (
            json,
            "{ \"a\":0, \"b\":1 }",
            json,
            "{ \"b\":1, \"a\":0 }",
            vec![json],
            true,
        ),
        (json, "[ -0, 0 ]", json, "[ 0, -0 ]", vec![json], false),
        (json, "1E400", json, "1E401", vec![json], true),
        (
            N::Xsd(D::DateTime),
            "2000-01-01T12:00:00Z",
            N::Xsd(D::DateTime),
            "2000-01-01T13:00:00+01:00",
            vec![N::Xsd(D::DateTime)],
            false,
        ),
        (
            N::Xsd(D::Boolean),
            "1",
            N::Xsd(D::Boolean),
            "true",
            vec![N::Xsd(D::Boolean)],
            true,
        ),
    ] {
        let mut f = Fixture::new();
        let (a, p) = (f.iri("urn:a"), f.iri("urn:p"));
        let l = typed(&mut f, sd.iri(), s);
        let r = typed(&mut f, td.iri(), t);
        let (outcome, _) = decide(&mut f, &selected, [[a, p, l]], [[a, p, r]]).await;
        assert_eq!(entailed(&outcome), Some(same), "{s} / {t}: {outcome:?}");
    }
}

#[tokio::test]
async fn literals_are_members_of_every_containing_datatype() {
    let mut f = Fixture::new();
    let (a, p, ty) = (f.iri("urn:a"), f.iri("urn:p"), f.iri(TYPE));
    let byte = typed(&mut f, N::Xsd(D::Byte).iri(), "1");
    let x = f.blank(1, "x").unwrap();
    let integer = f.iri(N::Xsd(D::Integer).iri());
    let string = f.iri(XSD_STRING);
    let selected = [N::Xsd(D::Byte), N::Xsd(D::Integer)];
    // `_:x` is typed by a selected datatype: that target shape is unsupported.
    let (outcome, _) = decide(
        &mut f,
        &selected,
        [[a, p, byte]],
        [[a, p, x], [x, ty, integer]],
    )
    .await;
    assert!(matches!(
        outcome,
        Rdf12EntailmentOutcome::Unsupported {
            restriction: Rdf12Restriction::SelectedDatatypeVariable,
            ..
        }
    ));
    // A token literal is an `xsd:string` value.
    let mut g = Fixture::new();
    let (a, p, ty) = (g.iri("urn:a"), g.iri("urn:p"), g.iri(TYPE));
    let token = typed(&mut g, N::Xsd(D::Token).iri(), "a");
    let x = g.blank(1, "x").unwrap();
    let string_class = g.iri(XSD_STRING);
    let _ = string;
    let (outcome, _) = decide(
        &mut g,
        &[N::Xsd(D::Token)],
        [[a, p, token]],
        [[a, p, x], [x, ty, string_class]],
    )
    .await;
    assert_eq!(entailed(&outcome), Some(true), "{outcome:?}");
    // The plain string "a" denotes the same value as the token.
    let mut h = Fixture::new();
    let (a, p) = (h.iri("urn:a"), h.iri("urn:p"));
    let token = typed(&mut h, N::Xsd(D::Token).iri(), "a");
    let plain = typed(&mut h, XSD_STRING, "a");
    let (outcome, _) = decide(
        &mut h,
        &[N::Xsd(D::Token)],
        [[a, p, token]],
        [[a, p, plain]],
    )
    .await;
    assert_eq!(entailed(&outcome), Some(true), "{outcome:?}");
}

#[tokio::test]
async fn selected_datatypes_have_witnesses() {
    let mut f = Fixture::new();
    let (s, p, ty) = (f.iri("urn:s"), f.iri("urn:p"), f.iri(TYPE));
    let x = f.blank(1, "x").unwrap();
    let c = f.blank(1, "c").unwrap();
    let (outcome, _) = decide(&mut f, &[N::Json], [[s, p, s]], [[x, ty, c]]).await;
    assert_eq!(entailed(&outcome), Some(true));
}

#[tokio::test]
async fn ill_typed_selected_literals_are_inconsistent_even_in_triple_terms() {
    let mut f = Fixture::new();
    let (s, p, o) = (f.iri("urn:s"), f.iri("urn:p"), f.iri("urn:o"));
    let bad = typed(&mut f, N::Xsd(D::Integer).iri(), "c");
    let quoted = f.quoted([s, p, bad]).await;
    let (outcome, diagnostics) =
        decide(&mut f, &[N::Xsd(D::Integer)], [[o, p, quoted]], [[s, p, o]]).await;
    assert!(
        matches!(outcome, Rdf12EntailmentOutcome::Inconsistent(_)),
        "{outcome:?}"
    );
    assert!(matches!(
        diagnostics.0.as_slice(),
        [Rdf12SourceDiagnostic::SelectedIllTypedLiteral {
            rule: N::Xsd(D::Integer),
            ..
        }]
    ));
    // Without the selection the literal is opaque and the triple term unsupported.
    let mut g = Fixture::new();
    let (s, p, o) = (g.iri("urn:s"), g.iri("urn:p"), g.iri("urn:o"));
    let bad = typed(&mut g, N::Xsd(D::Integer).iri(), "c");
    let quoted = g.quoted([s, p, bad]).await;
    let (outcome, _) = decide(&mut g, &[], [[o, p, quoted]], [[s, p, o]]).await;
    assert!(matches!(
        outcome,
        Rdf12EntailmentOutcome::Unsupported {
            restriction: Rdf12Restriction::TripleTerm,
            ..
        }
    ));
}

#[tokio::test]
async fn an_ill_typed_selected_target_literal_has_no_model() {
    let mut f = Fixture::new();
    let (s, p) = (f.iri("urn:s"), f.iri("urn:p"));
    let bad = typed(&mut f, N::Xsd(D::Byte).iri(), "128");
    let (outcome, diagnostics) =
        decide(&mut f, &[N::Xsd(D::Byte)], [[s, p, s]], [[s, p, bad]]).await;
    assert!(matches!(
        outcome,
        Rdf12EntailmentOutcome::NotEntailed {
            refutation: Rdf12Refutation::IllTypedSelectedTargetLiteral {
                rule: N::Xsd(D::Byte),
                ..
            },
            ..
        }
    ));
    assert!(diagnostics.0.is_empty());
}

#[tokio::test]
async fn disjoint_selected_membership_is_inconsistent_and_typed_resources_unsupported() {
    let mut f = Fixture::new();
    let (s, ty) = (f.iri("urn:s"), f.iri(TYPE));
    let boolean = f.iri(N::Xsd(D::Boolean).iri());
    let integer = f.iri(N::Xsd(D::Integer).iri());
    let selected = [N::Xsd(D::Boolean), N::Xsd(D::Integer)];
    let (outcome, diagnostics) = decide(
        &mut f,
        &selected,
        [[s, ty, boolean], [s, ty, integer]],
        [[s, ty, s]],
    )
    .await;
    assert!(
        matches!(outcome, Rdf12EntailmentOutcome::Inconsistent(_)),
        "{outcome:?}"
    );
    assert!(matches!(
        diagnostics.0.as_slice(),
        [Rdf12SourceDiagnostic::SelectedDatatypeConflict(_)]
    ));
    // A resource of a finite space may equal a named value: no verdict.
    let mut g = Fixture::new();
    let (s, ty) = (g.iri("urn:s"), g.iri(TYPE));
    let boolean = g.iri(N::Xsd(D::Boolean).iri());
    let (outcome, _) = decide(&mut g, &selected, [[s, ty, boolean]], [[s, ty, s]]).await;
    assert!(matches!(
        outcome,
        Rdf12EntailmentOutcome::Unsupported {
            restriction: Rdf12Restriction::SelectedDatatypeMember,
            ..
        }
    ));
}
