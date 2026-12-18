//! Selected rdf:XMLLiteral: DOM value identity, ill-typed content and disjointness.
#[allow(dead_code)]
mod selection_support;
use selection_support::selection;
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, NumericProofOutcome, NumericProofSearch, NumericValueError,
        NumericValueLimits, Rdfs12FragmentEntailment, Rdfs12FragmentError, Rdfs12FragmentLimits,
        Rdfs12FragmentOutcome, Rdfs12FragmentRefutation, Rdfs12FragmentRestriction,
        Rdfs12NumericConsistencyOutcome, Rdfs12SchemaEntailment,
    },
    reasoning::{
        AxiomFamily, Evidence, LiteralRuleSelection, NumericLiteralDiagnostic,
        NumericSourceDiagnostic, Rdfs12NumericSource, Rdfs12NumericSourceOutcome, ReasoningStore,
    },
};
use iri_rfc3987::Iri;
use rdf_reasoning::XsdDatatype as D;
use rdf_reasoning::{
    Rdf12Datatype, RdfSelectedDatatype as N, RdfSelectedValueError, RdfXmlLiteralError,
    XsdDatatype as Xd,
};
use rdf_reasoning::{RdfMappedDatatype as M, RdfSelectedDatatypeConflictId as C};
use rdf_structural_model::Literal;
use source_support::{Fixture, MemoryStore, config};
use std::num::{NonZeroU32, NonZeroU64};

const XML: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#XMLLiteral";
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
fn xml() -> LiteralRuleSelection {
    LiteralRuleSelection::default().with(N::XmlLiteral)
}
fn literal(f: &mut Fixture, iri: &str, s: &str) -> u64 {
    let l = Literal::typed(String::new(), Iri::parse_owned(iri.to_owned()).unwrap()).unwrap();
    f.literal_metadata(s, l.metadata().clone())
}
async fn prove(f: &Fixture, s: &[[u64; 3]], t: &[[u64; 3]]) -> NumericProofOutcome {
    let source = MemoryStore::new(s.iter().copied())
        .snapshot()
        .await
        .unwrap();
    let target = MemoryStore::new(t.iter().copied())
        .snapshot()
        .await
        .unwrap();
    NumericProofSearch::new(
        selection(&[D::Integer]).with(N::XmlLiteral),
        limits(),
        values(),
    )
    .check(&source, &target, &f.access)
    .await
    .unwrap()
}
async fn decide(
    f: &Fixture,
    s: &[[u64; 3]],
    t: &[[u64; 3]],
) -> Result<Rdfs12FragmentOutcome<u64>, Rdfs12FragmentError<u64, std::io::Error>> {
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
    .check_numeric(
        &source,
        &target,
        &f.access,
        selection(&[D::Integer]).with(N::XmlLiteral),
        values(),
    )
    .await
}
async fn consistency(
    f: &mut Fixture,
    selected: LiteralRuleSelection,
) -> Rdfs12NumericConsistencyOutcome<u64> {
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
fn source(selected: LiteralRuleSelection) -> Rdfs12NumericSource {
    Rdfs12NumericSource::new(
        selected,
        config(),
        values(),
        NonZeroU64::new(1_000_000).unwrap(),
    )
}

#[tokio::test]
async fn xml_literals_with_equal_dom_fragments_denote_one_value() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let first = literal(&mut f, XML, "<x b='1' c=\"2\">t</x>");
    let same = literal(&mut f, XML, "<x c='2' b='1'>t</x>");
    let other = literal(&mut f, XML, "<x b='1' c='2'>u</x>");
    let integer = literal(&mut f, D::Integer.iri(), "1");
    assert!(matches!(
        prove(&f, &[[a, p, first]], &[[a, p, same]]).await,
        NumericProofOutcome::Proved(_)
    ));
    assert!(matches!(
        prove(&f, &[[a, p, first]], &[[a, p, other]]).await,
        NumericProofOutcome::Unsupported(_)
    ));
    for different in [other, integer] {
        assert!(matches!(
            decide(&f, &[[a, p, first]], &[[a, p, different]])
                .await
                .unwrap(),
            Rdfs12FragmentOutcome::NotEntailed {
                refutation: Rdfs12FragmentRefutation::OrdinaryProjection,
                ..
            }
        ));
    }
    assert!(matches!(
        decide(&f, &[[a, p, first]], &[[a, p, same]]).await.unwrap(),
        Rdfs12FragmentOutcome::Entailed(_)
    ));
    // Unselected, the two spellings are different opaque terms.
    let source = MemoryStore::new([[a, p, first]]).snapshot().await.unwrap();
    let target = MemoryStore::new([[a, p, same]]).snapshot().await.unwrap();
    assert!(matches!(
        NumericProofSearch::new(selection(&[D::Integer]), limits(), values())
            .check(&source, &target, &f.access)
            .await
            .unwrap(),
        NumericProofOutcome::Unsupported(_)
    ));
}

#[tokio::test]
async fn invalid_xml_content_is_ill_typed_and_resource_refusals_are_errors() {
    // W3C rdfs-entailment-test001.
    let mut f = Fixture::new();
    let foo = f.iri("http://example.org/foo");
    let prop = f.iri("http://example.org/prop");
    let range = f.iri("http://www.w3.org/2000/01/rdf-schema#range");
    let class = f.iri(XML);
    let bad = literal(&mut f, XML, "<");
    f.store
        .inner
        .asserted
        .extend([[prop, range, class], [foo, prop, bad]]);
    let result = source(xml()).run(&mut f.store, &f.access).await.unwrap();
    let Rdfs12NumericSourceOutcome::Conflicting {
        diagnostic:
            NumericSourceDiagnostic::Literal(NumericLiteralDiagnostic::SelectedLexical {
                rule,
                occurrence,
                error,
                ..
            }),
        ..
    } = result
    else {
        panic!("XMLLiteral lexical witness: {result:?}")
    };
    assert_eq!(
        (rule, occurrence.literal, error),
        (
            N::XmlLiteral,
            bad,
            RdfSelectedValueError::XmlLiteral(RdfXmlLiteralError::InvalidLexical)
        )
    );
    // Root data triple without schema: the model procedure retains the witness.
    let mut g = Fixture::new();
    let a = g.iri("urn:a");
    let p = g.iri("urn:p");
    let bad = literal(&mut g, XML, "<a>");
    g.store.inner.asserted.insert([a, p, bad]);
    assert!(matches!(
        consistency(&mut g, xml()).await,
        Rdfs12NumericConsistencyOutcome::Inconsistent {
            diagnostic: NumericLiteralDiagnostic::SelectedLexical { .. },
            ..
        }
    ));
    // Unselected, the literal is opaque and the graph has a model.
    assert!(matches!(
        consistency(&mut g, LiteralRuleSelection::default()).await,
        Rdfs12NumericConsistencyOutcome::Consistent { .. }
    ));
    // A depth refusal is an execution error, never an inconsistency verdict.
    let mut h = Fixture::new();
    let a = h.iri("urn:a");
    let p = h.iri("urn:p");
    let deep = literal(
        &mut h,
        XML,
        &format!("{}{}", "<a>".repeat(70), "</a>".repeat(70)),
    );
    let ok = literal(&mut h, XML, "<a/>");
    h.store.inner.asserted.insert([a, p, deep]);
    let target = MemoryStore::new([[a, p, ok]]).snapshot().await.unwrap();
    let source = h.store.snapshot().await.unwrap();
    let config = config();
    assert!(matches!(
        Rdfs12FragmentEntailment::new(Rdfs12FragmentLimits::new(
            config.traversal,
            limits(),
            config.iri_bytes,
        ))
        .check_numeric(
            &source,
            &target,
            &h.access,
            selection(&[]).with(N::XmlLiteral),
            values(),
        )
        .await,
        Err(Rdfs12FragmentError::NumericValue {
            error: NumericValueError::Interpretation(RdfSelectedValueError::XmlLiteral(
                RdfXmlLiteralError::TooDeep
            )),
            ..
        })
    ));
}

#[tokio::test]
async fn valid_xml_literals_and_declarations_have_a_selected_model() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let class = f.iri(XML);
    let datatype = f.iri("http://www.w3.org/2000/01/rdf-schema#Datatype");
    let literal_class = f.iri("http://www.w3.org/2000/01/rdf-schema#Literal");
    let valid = literal(&mut f, XML, "text <b xmlns='urn:x'>&amp;</b><!--c-->");
    let empty = literal(&mut f, XML, "");
    f.store.inner.asserted.extend([
        [a, p, valid],
        [a, p, empty],
        [class, TYPE, datatype],
        [class, SUBCLASS, literal_class],
        [class, SUBCLASS, class],
    ]);
    let result = consistency(&mut f, xml()).await;
    assert!(
        matches!(result, Rdfs12NumericConsistencyOutcome::Consistent { .. }),
        "{result:?}"
    );
    // XMLLiteral is no numeric subclass: such an edge is outside the model theorem.
    let integer = f.iri(D::Integer.iri());
    f.store.inner.asserted.insert([class, SUBCLASS, integer]);
    assert!(matches!(
        consistency(&mut f, xml().with(N::Xsd(Xd::Integer))).await,
        Rdfs12NumericConsistencyOutcome::Unsupported { .. }
    ));
}

#[tokio::test]
async fn source_preparation_types_xml_literals_and_reports_disjoint_ranges() {
    for (range, expected) in [
        (
            Rdf12Datatype::String.iri(),
            C::try_new(N::XmlLiteral, M::Default(Rdf12Datatype::String)).unwrap(),
        ),
        (
            N::Xsd(Xd::Int).iri(),
            C::try_new(N::XmlLiteral, M::Selected(N::Xsd(Xd::Int))).unwrap(),
        ),
    ] {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let rdfs_range = f.iri("http://www.w3.org/2000/01/rdf-schema#range");
        let range_class = f.iri(range);
        let l = literal(&mut f, XML, "<a/>");
        f.store
            .inner
            .asserted
            .extend([[a, p, l], [p, rdfs_range, range_class]]);
        let result = source(xml().with(N::Xsd(Xd::Int)))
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
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let rdfs_range = f.iri("http://www.w3.org/2000/01/rdf-schema#range");
    let class = f.iri(XML);
    let l = literal(&mut f, XML, "<a/>");
    f.store
        .inner
        .asserted
        .extend([[a, p, l], [p, rdfs_range, class]]);
    let result = source(xml()).run(&mut f.store, &f.access).await.unwrap();
    assert!(
        matches!(result, Rdfs12NumericSourceOutcome::Prepared(_)),
        "{result:?}"
    );
    assert!(f.store.contains(&[l, TYPE, class]).await.unwrap());
    let typed = f
        .store
        .inner
        .evidence
        .iter()
        .find(|i| i.triple == [l, TYPE, class])
        .expect("typed XMLLiteral");
    assert!(matches!(
        typed.evidence,
        Evidence::SelectedLiteral {
            rule: N::XmlLiteral,
            ..
        }
    ));
    assert!(f.store.inner.evidence.iter().any(|i| matches!(
        i.evidence,
        Evidence::Axiom(AxiomFamily::Selected(N::XmlLiteral))
    )));
}

#[tokio::test]
async fn ill_typed_target_xml_literal_is_never_a_countermodel() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let good = literal(&mut f, XML, "<a/>");
    let bad = literal(&mut f, XML, "<a");
    assert!(matches!(
        decide(&f, &[[a, p, good]], &[[a, p, bad]]).await.unwrap(),
        Rdfs12FragmentOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::IllTypedLiteral,
            ..
        }
    ));
}
