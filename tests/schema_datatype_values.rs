//! RDFS ordinary-schema models in which used domain/range declarations into
//! datatype classes make resources denote literal values.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12FragmentLimits, Rdfs12FragmentRestriction, Rdfs12SchemaEntailment,
        Rdfs12SchemaOutcome,
    },
    reasoning::{OccurrenceLimits, ReasoningStore, RunLimits},
};
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
use source_support::{Fixture, MemoryStore};
use std::num::{NonZeroU32, NonZeroU64};

const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";

fn checker() -> Rdfs12SchemaEntailment {
    let u = |n| NonZeroU32::new(n).unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            OccurrenceLimits::new(u(16), n(1000), n(10000)),
            EntailmentLimits::new(u(32), u(32), u(128), n(100_000)),
            u(4096),
        ),
        RunLimits::new(u(32), n(3000), n(1_000_000)),
    )
}

struct Case {
    f: Fixture,
    domain: u64,
    range: u64,
    literal: u64,
}
impl Case {
    fn new() -> Self {
        let mut f = Fixture::new();
        Self {
            domain: f.iri(&format!("{RDFS}domain")),
            range: f.iri(&format!("{RDFS}range")),
            literal: f.iri(&format!("{RDFS}Literal")),
            f,
        }
    }
    fn iri(&mut self, name: &str) -> u64 {
        self.f.iri(&format!("urn:dv:{name}"))
    }
    fn datatype(&mut self, datatype: Xd) -> u64 {
        self.f.iri(datatype.iri())
    }
    async fn decide(
        &mut self,
        source: impl IntoIterator<Item = [u64; 3]>,
        target: impl IntoIterator<Item = [u64; 3]>,
        selected: &[Xd],
    ) -> Rdfs12SchemaOutcome<u64> {
        let selected: Vec<_> = selected.iter().map(|d| N::Xsd(*d)).collect();
        self.f.store.inner.asserted.extend(source);
        let source = self.f.store.snapshot().await.unwrap();
        let target = MemoryStore::new(target).snapshot().await.unwrap();
        checker()
            .run_selected(
                &source,
                &mut self.f.store,
                &target,
                &self.f.access,
                &selected[..],
            )
            .await
            .unwrap()
    }
}

fn unsupported(outcome: &Rdfs12SchemaOutcome<u64>) -> bool {
    matches!(
        outcome,
        Rdfs12SchemaOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::DatatypeRestrictedExtension,
            ..
        }
    )
}

// Negative: the object of a used `xsd:byte` range denotes a fresh byte value;
// nothing else holds of it.
#[tokio::test]
async fn a_used_datatype_range_is_decided_by_a_fresh_value() {
    let mut c = Case::new();
    let (p, q, s, o) = (c.iri("p"), c.iri("q"), c.iri("s"), c.iri("o"));
    let byte = c.datatype(Xd::Byte);
    let source = [[p, c.range, byte], [s, p, o]];
    let outcome = c.decide(source, [[s, q, o]], &[Xd::Byte, Xd::Short]).await;
    assert!(
        matches!(outcome, Rdfs12SchemaOutcome::NotEntailed { .. }),
        "{outcome:?}"
    );
    // Positive: ordinary consequences still hold, here through a subproperty.
    let mut c = Case::new();
    let (p, q, s, o) = (c.iri("p"), c.iri("q"), c.iri("s"), c.iri("o"));
    let sp = c.f.iri(&format!("{RDFS}subPropertyOf"));
    let byte = c.datatype(Xd::Byte);
    let source = [[p, c.range, byte], [p, sp, q], [s, p, o]];
    let outcome = c.decide(source, [[s, q, o]], &[Xd::Byte]).await;
    assert!(
        matches!(outcome, Rdfs12SchemaOutcome::Entailed(_)),
        "{outcome:?}"
    );
}

// A used domain into `xsd:dateTime` and a range into `rdfs:Literal`.
#[tokio::test]
async fn domains_and_literal_ranges_are_decided() {
    let mut c = Case::new();
    let (p, s, o) = (c.iri("p"), c.iri("s"), c.iri("o"));
    let x = c.f.blank(2, "x").unwrap();
    let date_time = c.datatype(Xd::DateTime);
    let source = [[p, c.domain, date_time], [s, p, o]];
    let outcome = c.decide(source, [[s, p, x]], &[Xd::DateTime]).await;
    assert!(
        matches!(outcome, Rdfs12SchemaOutcome::Entailed(_)),
        "{outcome:?}"
    );
    let mut c = Case::new();
    let (p, q, s, o) = (c.iri("p"), c.iri("q"), c.iri("s"), c.iri("o"));
    let source = [[p, c.range, c.literal], [s, p, o]];
    let outcome = c.decide(source, [[o, q, s]], &[]).await;
    assert!(
        matches!(outcome, Rdfs12SchemaOutcome::NotEntailed { .. }),
        "{outcome:?}"
    );
}

// Disjoint ranges of a used property, and a datatype IRI as a value.
#[tokio::test]
async fn disjoint_or_datatype_typings_are_inconsistent() {
    let mut c = Case::new();
    let (p, q, s, o) = (c.iri("p"), c.iri("q"), c.iri("s"), c.iri("o"));
    let (integer, string) = (c.datatype(Xd::Integer), c.datatype(Xd::String));
    let source = [[p, c.range, integer], [p, c.range, string], [s, p, o]];
    let outcome = c.decide(source, [[s, q, o]], &[Xd::Integer]).await;
    assert!(
        matches!(outcome, Rdfs12SchemaOutcome::Inconsistent { .. }),
        "{outcome:?}"
    );
    let mut c = Case::new();
    let (p, q, s) = (c.iri("p"), c.iri("q"), c.iri("s"));
    let (boolean, string) = (c.datatype(Xd::Boolean), c.datatype(Xd::String));
    let source = [[p, c.range, boolean], [s, p, string]];
    let outcome = c.decide(source, [[s, q, s]], &[Xd::Boolean]).await;
    assert!(
        matches!(outcome, Rdfs12SchemaOutcome::Inconsistent { .. }),
        "{outcome:?}"
    );
}

// Three objects of a boolean range: two are equal, which the single-model
// RDFS fragment does not decide. Two objects fit distinct truth values.
#[tokio::test]
async fn forced_equalities_remain_unsupported() {
    let mut c = Case::new();
    let (p, q, s) = (c.iri("p"), c.iri("q"), c.iri("s"));
    let (a, b, d) = (c.iri("a"), c.iri("b"), c.iri("d"));
    let boolean = c.datatype(Xd::Boolean);
    let source = [[p, c.range, boolean], [s, p, a], [s, p, b], [s, p, d]];
    let outcome = c.decide(source, [[s, q, a]], &[Xd::Boolean]).await;
    assert!(unsupported(&outcome), "{outcome:?}");
    let mut c = Case::new();
    let (p, q, s) = (c.iri("p"), c.iri("q"), c.iri("s"));
    let (a, b) = (c.iri("a"), c.iri("b"));
    let boolean = c.datatype(Xd::Boolean);
    let source = [[p, c.range, boolean], [s, p, a], [s, p, b]];
    let outcome = c.decide(source, [[s, q, a]], &[Xd::Boolean]).await;
    assert!(
        matches!(outcome, Rdfs12SchemaOutcome::NotEntailed { .. }),
        "{outcome:?}"
    );
    // `integer` split by `negativeInteger` and `nonNegativeInteger`: no region
    // holds exactly the integers' entailed datatypes.
    let mut c = Case::new();
    let (p, q, s, o) = (c.iri("p"), c.iri("q"), c.iri("s"), c.iri("o"));
    let integer = c.datatype(Xd::Integer);
    let selected = [Xd::Integer, Xd::NegativeInteger, Xd::NonNegativeInteger];
    let outcome = c
        .decide([[p, c.range, integer], [s, p, o]], [[s, q, o]], &selected)
        .await;
    assert!(unsupported(&outcome), "{outcome:?}");
}
