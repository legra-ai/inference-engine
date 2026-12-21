//! Subproperty paths and fixed-datatype domain/range declarations in the schema model.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12FragmentLimits, Rdfs12FragmentRestriction, Rdfs12SchemaEntailment,
        Rdfs12SchemaOutcome, Rdfs12SchemaRefutation, ValueModelLimits,
    },
    reasoning::{OccurrenceLimits, ReasoningStore, RunLimits},
};
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
use source_support::{Fixture, MemoryStore};
use std::num::{NonZeroU32, NonZeroU64};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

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

struct Vocabulary {
    f: Fixture,
    p: u64,
    q: u64,
    r: u64,
    a: u64,
    b: u64,
    ty: u64,
    property: u64,
    sp: u64,
    domain: u64,
    range: u64,
}
impl Vocabulary {
    fn new() -> Self {
        let mut f = Fixture::new();
        Self {
            p: f.iri("urn:dt:p"),
            q: f.iri("urn:dt:q"),
            r: f.iri("urn:dt:r"),
            a: f.iri("urn:dt:a"),
            b: f.iri("urn:dt:b"),
            ty: f.iri(&format!("{RDF}type")),
            property: f.iri(&format!("{RDF}Property")),
            sp: f.iri(&format!("{RDFS}subPropertyOf")),
            domain: f.iri(&format!("{RDFS}domain")),
            range: f.iri(&format!("{RDFS}range")),
            f,
        }
    }
    async fn decide(
        &mut self,
        source: impl IntoIterator<Item = [u64; 3]>,
        target: impl IntoIterator<Item = [u64; 3]>,
        selected: &[N],
    ) -> Rdfs12SchemaOutcome<u64> {
        self.f.store.inner.asserted.extend(source);
        let source = self.f.store.snapshot().await.unwrap();
        let target = MemoryStore::new(target).snapshot().await.unwrap();
        checker()
            .run_selected(
                &source,
                &mut self.f.store,
                &target,
                &self.f.access,
                selected,
                ValueModelLimits::new(
                    NonZeroU32::new(16).unwrap(),
                    NonZeroU32::MIN,
                    NonZeroU64::new(256).unwrap(),
                    NonZeroU64::new(256).unwrap(),
                ),
            )
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn disjoint_datatype_ranges_do_not_force_an_extensional_subproperty() {
    let mut v = Vocabulary::new();
    let integer = v.f.iri(&format!("{XSD}integer"));
    let string = v.f.iri(&format!("{XSD}string"));
    let (p, q) = (v.p, v.q);
    let source = [
        [p, v.ty, v.property],
        [p, v.range, integer],
        [p, v.range, string],
        [q, v.ty, v.property],
    ];
    let target = [[p, v.ty, v.property], [p, v.sp, q]];
    let outcome = v.decide(source, target, &[N::Xsd(Xd::Integer)]).await;
    assert!(matches!(
        outcome,
        Rdfs12SchemaOutcome::NotEntailed {
            refutation: Rdfs12SchemaRefutation::AbsentSubpropertyPath { .. },
            ..
        }
    ));
}

#[tokio::test]
async fn a_transitive_subproperty_path_is_not_refuted() {
    let mut v = Vocabulary::new();
    let (p, q, r) = (v.p, v.q, v.r);
    let outcome = v
        .decide([[p, v.sp, q], [q, v.sp, r]], [[p, v.sp, r]], &[])
        .await;
    assert!(matches!(
        outcome,
        Rdfs12SchemaOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::UnresolvedStandardConstraint,
            ..
        }
    ));
    let mut v = Vocabulary::new();
    let (p, r) = (v.p, v.r);
    let outcome = v.decide([[p, v.sp, v.q]], [[r, v.sp, p]], &[]).await;
    assert!(matches!(
        outcome,
        Rdfs12SchemaOutcome::NotEntailed {
            refutation: Rdfs12SchemaRefutation::AbsentSubpropertyPath { .. },
            ..
        }
    ));
}

#[tokio::test]
async fn a_reflexive_subproperty_pair_is_outside_the_certificate() {
    let mut v = Vocabulary::new();
    let p = v.p;
    let outcome = v.decide([[p, v.ty, v.property]], [[p, v.sp, p]], &[]).await;
    assert!(!matches!(outcome, Rdfs12SchemaOutcome::NotEntailed { .. }));
}

#[tokio::test]
async fn a_used_datatype_restricted_property_is_decided() {
    for via_subproperty in [false, true] {
        let mut v = Vocabulary::new();
        let string = v.f.iri(&format!("{XSD}string"));
        let (p, q, a, b) = (v.p, v.q, v.a, v.b);
        let mut source = vec![[p, v.domain, string]];
        source.push(if via_subproperty {
            [q, v.sp, p]
        } else {
            [a, p, b]
        });
        if via_subproperty {
            source.push([a, q, b]);
        }
        let outcome = v.decide(source, [[b, v.sp, a]], &[]).await;
        // The subject denotes a fresh string value; no subproperty pair follows.
        assert!(
            matches!(
                outcome,
                Rdfs12SchemaOutcome::NotEntailed {
                    refutation: Rdfs12SchemaRefutation::AbsentSubpropertyPath { .. },
                    ..
                }
            ),
            "{outcome:?}"
        );
    }
}

#[tokio::test]
async fn unselected_numeric_datatypes_remain_outside_the_grammar() {
    let mut v = Vocabulary::new();
    let integer = v.f.iri(&format!("{XSD}integer"));
    let (p, q) = (v.p, v.q);
    let outcome = v.decide([[p, v.range, integer]], [[p, v.sp, q]], &[]).await;
    assert!(matches!(
        outcome,
        Rdfs12SchemaOutcome::Unsupported {
            restriction: Rdfs12FragmentRestriction::UnsupportedSourceSchema,
            ..
        }
    ));
    let mut v = Vocabulary::new();
    let literal = v.f.iri(&format!("{RDFS}Literal"));
    let (p, q) = (v.p, v.q);
    let outcome = v.decide([[p, v.range, literal]], [[p, v.sp, q]], &[]).await;
    assert!(matches!(
        outcome,
        Rdfs12SchemaOutcome::NotEntailed {
            refutation: Rdfs12SchemaRefutation::AbsentSubpropertyPath { .. },
            ..
        }
    ));
}
