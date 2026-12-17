//! RDF-regime decisions: complete closure towards the target plus a canonical countermodel.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdf12Entailment, Rdf12EntailmentConfig, Rdf12EntailmentOutcome,
        Rdf12Refutation, Rdf12Restriction,
    },
    reasoning::{Rdf12SourceDiagnostic, ReasoningStore},
};
use rdf_structural_model::{LanguageTag, Literal};
use source_support::{Diagnostics, Fixture, MemoryStore, config};
use std::num::{NonZeroU32, NonZeroU64};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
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

async fn decide(
    fixture: &mut Fixture,
    source: impl IntoIterator<Item = [u64; 3]>,
    target: impl IntoIterator<Item = [u64; 3]>,
) -> (Rdf12EntailmentOutcome<u64>, Diagnostics) {
    fixture.store.inner.asserted.extend(source);
    let target = MemoryStore::new(target).snapshot().await.unwrap();
    let mut diagnostics = Diagnostics::default();
    let outcome = Rdf12Entailment::new(settings())
        .run(
            &mut fixture.store,
            &target,
            &fixture.access,
            &mut diagnostics,
        )
        .await
        .unwrap();
    (outcome, diagnostics)
}

fn entailed(outcome: &Rdf12EntailmentOutcome<u64>) -> Option<bool> {
    match outcome {
        Rdf12EntailmentOutcome::Entailed(_) => Some(true),
        Rdf12EntailmentOutcome::NotEntailed { .. } => Some(false),
        _ => None,
    }
}

#[tokio::test]
async fn a_statement_does_not_rdf_entail_its_reification() {
    let mut f = Fixture::new();
    let (s, p, o) = (f.iri("urn:s"), f.iri("urn:p"), f.iri("urn:o"));
    let r = f.blank(1, "r").unwrap();
    let ty = f.iri(&format!("{RDF}type"));
    let statement = f.iri(&format!("{RDF}Statement"));
    let subject = f.iri(&format!("{RDF}subject"));
    let predicate = f.iri(&format!("{RDF}predicate"));
    let object = f.iri(&format!("{RDF}object"));
    let (outcome, _) = decide(
        &mut f,
        [[s, p, o]],
        [
            [r, ty, statement],
            [r, subject, s],
            [r, predicate, p],
            [r, object, o],
        ],
    )
    .await;
    assert!(matches!(
        outcome,
        Rdf12EntailmentOutcome::NotEntailed {
            refutation: Rdf12Refutation::CanonicalModel,
            ..
        }
    ));
}

#[tokio::test]
async fn distinct_iris_with_a_literal_object_are_not_identified() {
    let mut f = Fixture::new();
    let (a, b, owes) = (
        f.iri("urn:André"),
        f.iri("urn:Andr%C3%A9"),
        f.iri("urn:owes"),
    );
    let amount = f.literal("2000");
    let (outcome, _) = decide(&mut f, [[a, owes, amount]], [[b, owes, amount]]).await;
    assert_eq!(entailed(&outcome), Some(false));
}

#[tokio::test]
async fn predicates_axioms_containers_and_datatype_witnesses_are_entailed() {
    let mut f = Fixture::new();
    let (s, p) = (f.iri("urn:s"), f.iri("urn:p"));
    let ty = f.iri(&format!("{RDF}type"));
    let property = f.iri(&format!("{RDF}Property"));
    let reifies = f.iri(&format!("{RDF}reifies"));
    let numbered = f.iri(&format!("{RDF}_937"));
    let string = f.iri(XSD_STRING);
    let x = f.blank(1, "x").unwrap();
    let hello = f.literal("hello");
    let (outcome, _) = decide(
        &mut f,
        [[s, p, hello]],
        [
            [p, ty, property],
            [ty, ty, property],
            [reifies, ty, property],
            [numbered, ty, property],
            [x, ty, string],
        ],
    )
    .await;
    assert_eq!(entailed(&outcome), Some(true));
}

#[tokio::test]
async fn a_typed_blank_is_matched_by_the_literal_it_types() {
    let mut f = Fixture::new();
    let (s, p) = (f.iri("urn:s"), f.iri("urn:p"));
    let ty = f.iri(&format!("{RDF}type"));
    let language = f.iri(&format!("{RDF}langString"));
    let hello = f.literal_metadata(
        "hello",
        Literal::language_tagged("", LanguageTag::try_new("en".to_owned()).unwrap())
            .metadata()
            .clone(),
    );
    let x = f.blank(1, "x").unwrap();
    let (outcome, _) = decide(&mut f, [[s, p, hello]], [[s, p, x], [x, ty, language]]).await;
    assert_eq!(entailed(&outcome), Some(true));
}

#[tokio::test]
async fn rdfs_only_consequences_are_not_rdf_entailed() {
    let mut f = Fixture::new();
    let (s, p) = (f.iri("urn:s"), f.iri("urn:p"));
    let (c, d) = (f.iri("urn:C"), f.iri("urn:D"));
    let ty = f.iri(&format!("{RDF}type"));
    let (outcome, _) = decide(&mut f, [[s, ty, c], [c, 2, d], [s, p, s]], [[s, ty, d]]).await;
    assert_eq!(entailed(&outcome), Some(false));
    let mut f = Fixture::new();
    let (s, p) = (f.iri("urn:s"), f.iri("urn:p"));
    let ty = f.iri(&format!("{RDF}type"));
    let resource = f.iri("http://www.w3.org/2000/01/rdf-schema#Resource");
    let (outcome, _) = decide(&mut f, [[s, p, s]], [[s, ty, resource]]).await;
    assert_eq!(entailed(&outcome), Some(false));
}

#[tokio::test]
async fn an_ill_typed_source_literal_is_inconsistent() {
    let mut f = Fixture::new();
    let (s, p) = (f.iri("urn:s"), f.iri("urn:p"));
    let bad = f.literal("\0");
    let (outcome, diagnostics) = decide(&mut f, [[s, p, bad]], [[p, p, p]]).await;
    assert!(matches!(outcome, Rdf12EntailmentOutcome::Inconsistent(_)));
    assert!(matches!(
        diagnostics.0.as_slice(),
        [Rdf12SourceDiagnostic::IllTypedLiteral { .. }]
    ));
}

#[tokio::test]
async fn disjoint_default_datatype_membership_is_inconsistent() {
    let mut f = Fixture::new();
    let s = f.iri("urn:s");
    let ty = f.iri(&format!("{RDF}type"));
    let string = f.iri(XSD_STRING);
    let language = f.iri(&format!("{RDF}langString"));
    let (outcome, diagnostics) =
        decide(&mut f, [[s, ty, string], [s, ty, language]], [[s, ty, s]]).await;
    assert!(matches!(outcome, Rdf12EntailmentOutcome::Inconsistent(_)));
    assert!(matches!(
        diagnostics.0.as_slice(),
        [Rdf12SourceDiagnostic::DatatypeConflict(_)]
    ));
}

#[tokio::test]
async fn an_ill_typed_target_literal_has_no_model() {
    let mut f = Fixture::new();
    let (s, p) = (f.iri("urn:s"), f.iri("urn:p"));
    let bad = f.literal("\0");
    let (outcome, diagnostics) = decide(&mut f, [[s, p, s]], [[s, p, bad]]).await;
    assert!(matches!(
        outcome,
        Rdf12EntailmentOutcome::NotEntailed {
            refutation: Rdf12Refutation::IllTypedTargetLiteral { .. },
            ..
        }
    ));
    assert!(diagnostics.0.is_empty());
}

#[tokio::test]
async fn triple_terms_remain_outside_the_decided_fragment() {
    let mut f = Fixture::new();
    let (s, p, o) = (f.iri("urn:s"), f.iri("urn:p"), f.iri("urn:o"));
    let quoted = f.quoted([s, p, o]).await;
    let (outcome, _) = decide(&mut f, [[s, p, quoted]], [[s, p, o]]).await;
    assert!(matches!(
        outcome,
        Rdf12EntailmentOutcome::Unsupported {
            restriction: Rdf12Restriction::TripleTerm,
            ..
        }
    ));
}

#[tokio::test]
async fn literal_subjects_are_generalized_input() {
    let mut f = Fixture::new();
    let p = f.iri("urn:p");
    let hello = f.literal("hello");
    let (outcome, _) = decide(&mut f, [[hello, p, p]], [[p, p, p]]).await;
    assert!(matches!(
        outcome,
        Rdf12EntailmentOutcome::Unsupported {
            restriction: Rdf12Restriction::GeneralizedPosition,
            ..
        }
    ));
}
