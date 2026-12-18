//! Selected float/double typing, source consistency and disjointness are decided.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, NumericValueLimits, Rdfs12FragmentLimits,
        Rdfs12NumericConsistencyOutcome, Rdfs12SchemaEntailment,
    },
    reasoning::{
        DatatypeConflictLimits, LiteralRole, NumericDatatypeConflict,
        NumericDatatypeConflictChecker, NumericDatatypeConflictSink, NumericLiteralDiagnostic,
        NumericSourceDiagnostic, Rdfs12NumericSource, Rdfs12NumericSourceOutcome, ReasoningStore,
    },
};
use rdf_reasoning::{Rdf12Datatype, RdfSelectedDatatype as N, XsdDatatype as Xd};
use rdf_reasoning::{RdfMappedDatatype as M, RdfSelectedDatatypeConflictId as C};
use rdf_structural_model::Literal;
use source_support::{Fixture, config};
use std::{
    io,
    num::{NonZeroU32, NonZeroU64},
};

const TYPE: u64 = 1;
const SUBCLASS: u64 = 2;
fn values() -> NumericValueLimits {
    NumericValueLimits::new(32768, 1000000).unwrap()
}
fn literal(f: &mut Fixture, d: N, text: &str) -> u64 {
    let l = Literal::typed("", iri_rfc3987::Iri::parse(d.iri()).unwrap().into()).unwrap();
    f.literal_metadata(text, l.metadata().clone())
}
fn schema() -> Rdfs12SchemaEntailment {
    let config = config();
    let u = |n| NonZeroU32::new(n).unwrap();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            config.traversal,
            EntailmentLimits::new(u(32), u(32), u(64), NonZeroU64::new(100000).unwrap()),
            u(4096),
        ),
        config.structural,
    )
}
fn source(selected: &[N]) -> Rdfs12NumericSource {
    Rdfs12NumericSource::new(
        selected,
        config(),
        values(),
        NonZeroU64::new(1000000).unwrap(),
    )
}
async fn consistency(f: &mut Fixture, selected: &[N]) -> Rdfs12NumericConsistencyOutcome<u64> {
    let graph = f.store.snapshot().await.unwrap();
    schema()
        .check_numeric_consistency(&graph, &f.access, selected, values())
        .await
        .unwrap()
}
#[derive(Default)]
struct Sink(Vec<NumericDatatypeConflict<u64>>);
impl NumericDatatypeConflictSink for Sink {
    type Term = u64;
    type Error = io::Error;
    async fn record(&mut self, d: NumericDatatypeConflict<u64>) -> io::Result<()> {
        self.0.push(d);
        Ok(())
    }
}

#[tokio::test]
async fn special_floating_forms_and_declarations_have_a_selected_model() {
    for d in [N::Xsd(Xd::Float), N::Xsd(Xd::Double)] {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let class = f.iri(d.iri());
        let datatype = f.iri("http://www.w3.org/2000/01/rdf-schema#Datatype");
        let literal_class = f.iri("http://www.w3.org/2000/01/rdf-schema#Literal");
        f.store.inner.asserted.extend([
            [class, TYPE, datatype],
            [class, SUBCLASS, literal_class],
            [class, SUBCLASS, class],
        ]);
        for text in ["0", "-0", "NaN", "INF", "+INF", "-INF", "1e999", "1.5E-3"] {
            let l = literal(&mut f, d, text);
            f.store.inner.asserted.insert([a, p, l]);
        }
        let result = consistency(&mut f, &[d]).await;
        assert!(
            matches!(result, Rdfs12NumericConsistencyOutcome::Consistent { .. }),
            "{d:?}: {result:?}"
        );
        assert!(f.store.inner.inferred.is_empty());
    }
}

#[tokio::test]
async fn ill_typed_selected_floating_literals_are_inconsistent() {
    for d in [N::Xsd(Xd::Float), N::Xsd(Xd::Double)] {
        for text in ["flargh", "inf", "Infinity", " 1", "1e", "", "0x1p3"] {
            let mut f = Fixture::new();
            let a = f.iri("urn:a");
            let p = f.iri("urn:p");
            let bad = literal(&mut f, d, text);
            f.store.inner.asserted.insert([a, p, bad]);
            let Rdfs12NumericConsistencyOutcome::Inconsistent {
                diagnostic:
                    NumericLiteralDiagnostic::SelectedLexical {
                        rule, occurrence, ..
                    },
                ..
            } = consistency(&mut f, &[d]).await
            else {
                panic!("{d:?} {text:?} lexical witness")
            };
            assert_eq!((rule, occurrence.literal), (d, bad));
            // Unselected, the same literal is opaque and therefore satisfiable.
            assert!(matches!(
                consistency(&mut f, &[N::Xsd(Xd::Integer), N::Xsd(Xd::Decimal)]).await,
                Rdfs12NumericConsistencyOutcome::Consistent { .. }
            ));
        }
    }
}

#[tokio::test]
async fn cross_space_subclass_edges_are_not_admitted_to_the_model() {
    for (a, b) in [
        (N::Xsd(Xd::Float), N::Xsd(Xd::Double)),
        (N::Xsd(Xd::Decimal), N::Xsd(Xd::Float)),
        (N::Xsd(Xd::Double), N::Xsd(Xd::Integer)),
    ] {
        let mut f = Fixture::new();
        let x = f.iri(a.iri());
        let y = f.iri(b.iri());
        f.store.inner.asserted.insert([x, SUBCLASS, y]);
        assert!(matches!(
            consistency(&mut f, &[a, b]).await,
            Rdfs12NumericConsistencyOutcome::Unsupported { .. }
        ));
    }
}

#[tokio::test]
async fn disjoint_selected_spaces_witness_one_shared_member() {
    for pair in C::selected(&N::ALL) {
        let [M::Selected(first), M::Selected(second)] = pair.datatypes() else {
            continue;
        };
        let mut f = Fixture::new();
        let member = f.iri("urn:member");
        let other = f.iri("urn:other");
        let x = f.iri(first.iri());
        let y = f.iri(second.iri());
        f.store
            .inner
            .asserted
            .extend([[member, TYPE, x], [other, TYPE, y]]);
        let limits = DatatypeConflictLimits::new(
            NonZeroU64::new(4).unwrap(),
            NonZeroU64::new(10000).unwrap(),
        );
        let checker = NumericDatatypeConflictChecker::new(&[first, second], limits);
        let mut sink = Sink::default();
        let report = checker
            .run(&mut f.store, LiteralRole::Source, &mut sink)
            .await
            .unwrap();
        assert_eq!(report.diagnostics, 0, "{pair:?}");
        f.store.inner.asserted.insert([member, TYPE, y]);
        checker
            .run(&mut f.store, LiteralRole::Source, &mut sink)
            .await
            .unwrap();
        assert_eq!(sink.0.len(), 1, "{pair:?}");
        assert_eq!(sink.0[0].id, pair);
        assert_eq!(sink.0[0].member, member);
        assert_eq!(sink.0[0].premises, [[member, TYPE, x], [member, TYPE, y]]);
        // Selecting only one side never manufactures the pair.
        let one = NumericDatatypeConflictChecker::new(&[first], limits);
        let mut sink = Sink::default();
        one.run(&mut f.store, LiteralRole::Source, &mut sink)
            .await
            .unwrap();
        assert!(sink.0.is_empty());
    }
}

#[tokio::test]
async fn floating_and_default_spaces_are_disjoint() {
    for d in [N::Xsd(Xd::Float), N::Xsd(Xd::Double)] {
        let mut f = Fixture::new();
        let member = f.iri("urn:member");
        let x = f.iri(d.iri());
        let s = f.iri(Rdf12Datatype::String.iri());
        f.store
            .inner
            .asserted
            .extend([[member, TYPE, x], [member, TYPE, s]]);
        let mut sink = Sink::default();
        NumericDatatypeConflictChecker::new(
            &[d],
            DatatypeConflictLimits::new(
                NonZeroU64::new(4).unwrap(),
                NonZeroU64::new(1000).unwrap(),
            ),
        )
        .run(&mut f.store, LiteralRole::Source, &mut sink)
        .await
        .unwrap();
        assert_eq!(
            sink.0.iter().map(|c| c.id).collect::<Vec<_>>(),
            [C::try_new(d, M::Default(Rdf12Datatype::String)).unwrap()]
        );
    }
}

#[tokio::test]
async fn source_preparation_types_floats_and_detects_cross_space_ranges() {
    for (value, range) in [
        (N::Xsd(Xd::Decimal), N::Xsd(Xd::Float)),
        (N::Xsd(Xd::Float), N::Xsd(Xd::Double)),
        (N::Xsd(Xd::Double), N::Xsd(Xd::Integer)),
        (N::Xsd(Xd::Float), N::Xsd(Xd::Decimal)),
    ] {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let rdfs_range = f.iri("http://www.w3.org/2000/01/rdf-schema#range");
        let range_class = f.iri(range.iri());
        let value_class = f.iri(value.iri());
        let l = literal(&mut f, value, "1");
        f.store
            .inner
            .asserted
            .extend([[a, p, l], [p, rdfs_range, range_class]]);
        let result = source(&[value, range])
            .run(&mut f.store, &f.access)
            .await
            .unwrap();
        let Rdfs12NumericSourceOutcome::Conflicting {
            diagnostic: NumericSourceDiagnostic::Datatype(witness),
            ..
        } = result
        else {
            panic!("{value:?}/{range:?} disjointness: {result:?}")
        };
        assert_eq!(witness.member, l);
        assert_eq!(witness.id, C::try_new(value, M::Selected(range)).unwrap());
        assert!(witness.premises.contains(&[l, TYPE, value_class]));
        assert!(witness.premises.contains(&[l, TYPE, range_class]));
    }
}

#[tokio::test]
async fn source_preparation_accepts_same_space_floating_ranges() {
    for d in [N::Xsd(Xd::Float), N::Xsd(Xd::Double)] {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let rdfs_range = f.iri("http://www.w3.org/2000/01/rdf-schema#range");
        let class = f.iri(d.iri());
        let zero = literal(&mut f, d, "-0");
        let nan = literal(&mut f, d, "NaN");
        f.store
            .inner
            .asserted
            .extend([[a, p, zero], [a, p, nan], [p, rdfs_range, class]]);
        let result = source(&N::ALL).run(&mut f.store, &f.access).await.unwrap();
        let Rdfs12NumericSourceOutcome::Prepared(report) = result else {
            panic!("{d:?} prepared: {result:?}")
        };
        assert_eq!(report.literals.diagnostics, 0);
        assert!(f.store.contains(&[zero, TYPE, class]).await.unwrap());
        assert!(f.store.contains(&[nan, TYPE, class]).await.unwrap());
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let bad = literal(&mut f, d, "nan");
        f.store.inner.asserted.insert([a, p, bad]);
        assert!(matches!(
            source(&[d]).run(&mut f.store, &f.access).await.unwrap(),
            Rdfs12NumericSourceOutcome::Conflicting {
                diagnostic: NumericSourceDiagnostic::Literal(
                    NumericLiteralDiagnostic::SelectedLexical { .. }
                ),
                ..
            }
        ));
    }
}
