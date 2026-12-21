//! RDFS value cases: resources share values or split between regions, and each
//! case is closed on its own. Also target typings into datatype classes.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, Rdfs12FragmentError, Rdfs12FragmentLimits, Rdfs12FragmentRestriction,
        Rdfs12SchemaEntailment, Rdfs12SchemaOutcome, Rdfs12SchemaRefutation, ValueModelError,
        ValueModelLimits,
    },
    reasoning::{OccurrenceLimits, ReasoningStore, RunLimits},
};
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
use source_support::{Fixture, MemoryStore};
use std::{
    io,
    num::{NonZeroU32, NonZeroU64},
};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";

type Triple = [u64; 3];
type Outcome = Rdfs12SchemaOutcome<u64>;

fn checker() -> Rdfs12SchemaEntailment {
    let u = |n| NonZeroU32::new(n).unwrap();
    let n = |v| NonZeroU64::new(v).unwrap();
    Rdfs12SchemaEntailment::new(
        Rdfs12FragmentLimits::new(
            OccurrenceLimits::new(u(16), n(10_000), n(100_000)),
            EntailmentLimits::new(u(32), u(32), u(128), n(1_000_000)),
            u(4096),
        ),
        RunLimits::new(u(32), n(3000), n(1_000_000)),
    )
}
fn models(resources: u32, cases: u64) -> ValueModelLimits {
    ValueModelLimits::new(
        NonZeroU32::new(resources).unwrap(),
        NonZeroU32::MIN,
        NonZeroU64::new(cases).unwrap(),
        NonZeroU64::new(1000).unwrap(),
    )
}

/// Vocabulary and fixture terms; ordinary names live in `urn:vc:`.
struct Case {
    f: Fixture,
    ty: u64,
    sp: u64,
    sc: u64,
    range: u64,
    domain: u64,
    literal: u64,
}
impl Case {
    fn new() -> Self {
        let mut f = Fixture::new();
        Self {
            ty: f.iri(&format!("{RDF}type")),
            sp: f.iri(&format!("{RDFS}subPropertyOf")),
            sc: f.iri(&format!("{RDFS}subClassOf")),
            range: f.iri(&format!("{RDFS}range")),
            domain: f.iri(&format!("{RDFS}domain")),
            literal: f.iri(&format!("{RDFS}Literal")),
            f,
        }
    }
    fn names<const K: usize>(&mut self, names: [&str; K]) -> [u64; K] {
        names.map(|name| self.f.iri(&format!("urn:vc:{name}")))
    }
    fn xsd(&mut self, datatype: Xd) -> u64 {
        self.f.iri(datatype.iri())
    }
    fn blank(&mut self, label: &str) -> u64 {
        self.f.blank(2, label).unwrap()
    }
    /// `p` ranges over the zero duration, the only value of both datatypes.
    fn zero_duration(&mut self, p: u64) -> [Triple; 2] {
        [Xd::YearMonthDuration, Xd::DayTimeDuration].map(|d| [p, self.range, self.xsd(d)])
    }
    async fn attempt(
        mut self,
        source: impl IntoIterator<Item = Triple>,
        target: impl IntoIterator<Item = Triple>,
        selected: &[Xd],
        limits: ValueModelLimits,
    ) -> Result<Outcome, Rdfs12FragmentError<u64, io::Error>> {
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
                limits,
            )
            .await
    }
    async fn decide(
        self,
        source: impl IntoIterator<Item = Triple>,
        target: impl IntoIterator<Item = Triple>,
        selected: &[Xd],
    ) -> Outcome {
        self.attempt(source, target, selected, models(16, 256))
            .await
            .unwrap()
    }
}

const DURATIONS: [Xd; 2] = [Xd::YearMonthDuration, Xd::DayTimeDuration];

#[track_caller]
fn entailed(outcome: &Outcome) -> u64 {
    let Rdfs12SchemaOutcome::Entailed(report) = outcome else {
        panic!("{outcome:?}");
    };
    report.values.cases
}
#[track_caller]
fn refuted(outcome: &Outcome, typing: bool) {
    let Rdfs12SchemaOutcome::NotEntailed { refutation, .. } = outcome else {
        panic!("{outcome:?}");
    };
    let expected = if typing {
        Rdfs12SchemaRefutation::DatatypeProjection
    } else {
        Rdfs12SchemaRefutation::OrdinaryProjection
    };
    assert_eq!(*refutation, expected);
}
fn restricted(outcome: &Outcome, expected: Rdfs12FragmentRestriction) -> bool {
    matches!(outcome, Rdfs12SchemaOutcome::Unsupported { restriction, .. } if *restriction == expected)
}

// Three objects of a boolean range: at least two are equal. An edge between
// every pair makes a self-loop hold in every case; a path of two edges does not.
#[tokio::test]
async fn three_truth_values_force_an_equality() {
    for (closed, limit) in [(true, 256), (false, 256)] {
        let mut c = Case::new();
        let [p, s, e, a, b, d] = c.names(["p", "s", "e", "a", "b", "d"]);
        let x = c.blank("x");
        let boolean = c.xsd(Xd::Boolean);
        let mut source = vec![
            [p, c.range, boolean],
            [s, p, a],
            [s, p, b],
            [s, p, d],
            [a, e, b],
            [b, e, d],
        ];
        if closed {
            source.push([d, e, a]);
        }
        let outcome = c
            .attempt(source, [[x, e, x]], &[Xd::Boolean], models(16, limit))
            .await
            .unwrap();
        if closed {
            assert_eq!(entailed(&outcome), 4);
        } else {
            refuted(&outcome, false);
        }
    }
}

// An equated property carries its subproperty, domain and range declarations.
#[tokio::test]
async fn equating_properties_closes_their_schema_again() {
    for used in [true, false] {
        let mut c = Case::new();
        let [p, q, s, a, b, u, v] = c.names(["p", "q", "s", "a", "b", "u", "v"]);
        let string = c.xsd(Xd::String);
        let mut source = c.zero_duration(p).to_vec();
        source.extend([[s, p, a], [s, p, b], [b, c.sp, q], [b, c.range, string]]);
        if used {
            source.push([u, a, v]);
        }
        let target = [[u, q, v], [v, c.ty, string], [v, c.ty, c.literal]];
        let outcome = c.decide(source, target, &DURATIONS).await;
        if used {
            assert_eq!(entailed(&outcome), 1);
        } else {
            refuted(&outcome, false);
        }
    }
}

// The typings that an equality adds constrain further resources.
#[tokio::test]
async fn consequences_of_a_case_open_further_cases() {
    for closed in [true, false] {
        let mut c = Case::new();
        let [p, s, a, b, u, e] = c.names(["p", "s", "a", "b", "u", "e"]);
        let [k, l, m] = c.names(["k", "l", "m"]);
        let x = c.blank("x");
        let boolean = c.xsd(Xd::Boolean);
        let mut source = c.zero_duration(p).to_vec();
        source.extend([[s, p, a], [s, p, b], [b, c.range, boolean]]);
        source.extend([[u, a, k], [u, a, l], [u, a, m], [k, e, l], [l, e, m]]);
        if closed {
            source.push([m, e, k]);
        }
        let selected = [DURATIONS[0], DURATIONS[1], Xd::Boolean];
        let outcome = c.decide(source, [[x, e, x]], &selected).await;
        if closed {
            assert_eq!(entailed(&outcome), 5);
        } else {
            refuted(&outcome, false);
        }
    }
}

#[tokio::test]
async fn a_source_without_a_consistent_case_is_inconsistent() {
    let mut c = Case::new();
    let [p, s, a, b, u, v] = c.names(["p", "s", "a", "b", "u", "v"]);
    let (string, byte) = (c.xsd(Xd::String), c.xsd(Xd::Byte));
    let mut source = c.zero_duration(p).to_vec();
    source.extend([
        [s, p, a],
        [s, p, b],
        [b, c.range, string],
        [a, c.range, byte],
        [u, a, v],
    ]);
    let selected = [DURATIONS[0], DURATIONS[1], Xd::Byte];
    let outcome = c.decide(source, [[u, a, v]], &selected).await;
    assert!(
        matches!(&outcome, Rdfs12SchemaOutcome::Inconsistent { occurrence } if occurrence.term == v),
        "{outcome:?}"
    );
}

// A contradictory case is no countermodel: `a` and `b` cannot be equal, because
// `b` as a property would then type `v` by two disjoint datatypes.
#[tokio::test]
async fn contradictory_cases_are_discarded() {
    let mut c = Case::new();
    let [p, s, e, f, a, b, d] = c.names(["p", "s", "e", "f", "a", "b", "d"]);
    let [u, v] = c.names(["u", "v"]);
    let x = c.blank("x");
    let (boolean, string, byte) = (c.xsd(Xd::Boolean), c.xsd(Xd::String), c.xsd(Xd::Byte));
    let source = [
        [p, c.range, boolean],
        [s, p, a],
        [s, p, b],
        [s, p, d],
        [b, c.range, string],
        [a, c.range, byte],
        [u, a, v],
        [a, e, d],
        [b, e, d],
        [s, f, s],
    ];
    let outcome = c
        .decide(source, [[x, e, x]], &[Xd::Boolean, Xd::Byte])
        .await;
    entailed(&outcome);
}

// `integer` split by `negativeInteger` and `nonNegativeInteger`: no region
// holds exactly the entailed datatypes, so each half is one case.
#[tokio::test]
async fn split_regions_are_decided_by_cases() {
    let selected = [
        Xd::Decimal,
        Xd::Integer,
        Xd::NegativeInteger,
        Xd::NonNegativeInteger,
    ];
    for (class, holds) in [
        (Xd::Integer, true),
        (Xd::Decimal, true),
        (Xd::NonNegativeInteger, false),
        (Xd::NegativeInteger, false),
    ] {
        let mut c = Case::new();
        let [p, s, o] = c.names(["p", "s", "o"]);
        let x = c.blank("x");
        let (integer, class) = (c.xsd(Xd::Integer), c.xsd(class));
        let target = [[s, p, x], [x, c.ty, class]];
        let source = [[p, c.range, integer], [s, p, o]];
        let outcome = c.decide(source, target, &selected).await;
        if holds {
            assert_eq!(entailed(&outcome), 2);
        } else {
            refuted(&outcome, true);
        }
    }
}

// Datatype typings of the target, without any case.
#[tokio::test]
async fn target_datatype_typings_are_decided() {
    let selected = [Xd::Byte, Xd::UnsignedByte, Xd::Short, Xd::Boolean];
    for (class, of_object, holds) in [
        (Some(Xd::Byte), true, true),
        (Some(Xd::Short), true, true),
        (None, true, true),
        (Some(Xd::UnsignedByte), true, false),
        (Some(Xd::Boolean), true, false),
        (Some(Xd::String), true, false),
        // Not in the map: no value space, so no member in the model.
        (Some(Xd::Integer), true, false),
        (Some(Xd::Byte), false, false),
        (None, false, false),
    ] {
        let mut c = Case::new();
        let [p, s, o] = c.names(["p", "s", "o"]);
        let byte = c.xsd(Xd::Byte);
        let class = class.map_or(c.literal, |class| c.xsd(class));
        let subject = if of_object { o } else { s };
        let source = [[p, c.range, byte], [s, p, o]];
        let target = [[subject, c.ty, class]];
        let outcome = c.decide(source, target, &selected).await;
        if holds {
            entailed(&outcome);
        } else {
            refuted(&outcome, true);
        }
    }
}

// A blank with datatype typings only is satisfied by any common value.
#[tokio::test]
async fn unconstrained_target_blanks_follow_the_value_spaces() {
    let selected = [Xd::Byte, Xd::UnsignedByte, Xd::Boolean];
    for (classes, holds) in [
        ([Xd::Byte, Xd::UnsignedByte], true),
        ([Xd::Byte, Xd::Boolean], false),
        ([Xd::Byte, Xd::Integer], false),
    ] {
        let mut c = Case::new();
        let [p, s] = c.names(["p", "s"]);
        let x = c.blank("x");
        let mut target = classes.map(|class| [x, c.ty, c.xsd(class)]).to_vec();
        target.push([x, c.ty, c.literal]);
        let outcome = c.decide([[s, p, s]], target, &selected).await;
        if holds {
            entailed(&outcome);
        } else {
            refuted(&outcome, true);
        }
    }
    // The ordinary class could contain an unnamed byte: no verdict.
    let mut c = Case::new();
    let [p, s, class] = c.names(["p", "s", "class"]);
    let x = c.blank("x");
    let target = [[x, c.ty, c.xsd(Xd::Byte)], [x, c.ty, class]];
    let outcome = c.decide([[s, p, s]], target, &selected).await;
    assert!(
        restricted(
            &outcome,
            Rdfs12FragmentRestriction::UnresolvedStandardConstraint
        ),
        "{outcome:?}"
    );
}

// Direct source typings denote values exactly like range-derived ones.
#[tokio::test]
async fn asserted_datatype_typings_are_admitted() {
    let mut c = Case::new();
    let [p, a, s] = c.names(["p", "a", "s"]);
    let (byte, short) = (c.xsd(Xd::Byte), c.xsd(Xd::Short));
    let source = [[a, c.ty, byte], [s, p, a]];
    let target = [[s, p, a], [a, c.ty, short]];
    let outcome = c.decide(source, target, &[Xd::Byte, Xd::Short]).await;
    entailed(&outcome);
}

// Schema refutations read the declarations of equated names together.
#[tokio::test]
async fn schema_refutations_follow_the_equalities() {
    for declared in [true, false] {
        let mut c = Case::new();
        let [p, s, a, b, k, l] = c.names(["p", "s", "a", "b", "k", "l"]);
        let mut source = c.zero_duration(p).to_vec();
        source.extend([[s, p, a], [s, p, b], [a, c.sc, k], [a, c.domain, k]]);
        let class = if declared { k } else { l };
        let target = [[b, c.sc, class], [b, c.domain, class]];
        let outcome = c.decide(source, target, &DURATIONS).await;
        if declared {
            assert!(
                restricted(
                    &outcome,
                    Rdfs12FragmentRestriction::UnresolvedStandardConstraint
                ),
                "{outcome:?}"
            );
        } else {
            assert!(
                matches!(
                    outcome,
                    Rdfs12SchemaOutcome::NotEntailed {
                        refutation: Rdfs12SchemaRefutation::AbsentSubclassPath { .. }
                            | Rdfs12SchemaRefutation::AbsentDeclaration { .. },
                        ..
                    }
                ),
                "{outcome:?}"
            );
        }
    }
}

// Triple terms with equal components are equal, also through a shared blank.
#[tokio::test]
async fn equalities_apply_inside_triple_terms() {
    let mut c = Case::new();
    let [p, s, a, b, k, o] = c.names(["p", "s", "a", "b", "k", "o"]);
    let [r1, r2] = c.names(["r1", "r2"]);
    let x = c.blank("x");
    let of_a = c.f.quoted([a, k, o]).await;
    let of_b = c.f.quoted([b, k, o]).await;
    let mut source = c.zero_duration(p).to_vec();
    source.extend([[s, p, a], [s, p, b], [s, r1, of_a], [s, r2, of_b]]);
    let target = [[s, r1, of_b], [s, r1, x], [s, r2, x]];
    assert_eq!(entailed(&c.decide(source, target, &DURATIONS).await), 1);
}

// The model does not cover an equality with a reserved name or a triple term.
#[tokio::test]
async fn structured_equalities_remain_unsupported() {
    for triple_term in [true, false] {
        let mut c = Case::new();
        let [p, q, s, a] = c.names(["p", "q", "s", "a"]);
        let structured = if triple_term {
            c.f.quoted([s, q, a]).await
        } else {
            c.f.iri(&format!("{RDFS}Class"))
        };
        let mut source = c.zero_duration(p).to_vec();
        source.extend([[s, p, a], [s, p, structured]]);
        let outcome = c.decide(source, [[s, q, a]], &DURATIONS).await;
        assert!(
            restricted(
                &outcome,
                Rdfs12FragmentRestriction::DatatypeRestrictedExtension
            ),
            "{outcome:?}"
        );
    }
}

// A typed triple term with an equated component may equal another triple term, so
// its value is not a free choice.
#[tokio::test]
async fn typed_triple_terms_with_equated_components_remain_unsupported() {
    let mut c = Case::new();
    let [p, q, s, a, b, k, o] = c.names(["p", "q", "s", "a", "b", "k", "o"]);
    let term = c.f.quoted([a, k, o]).await;
    let string = c.xsd(Xd::String);
    let mut source = c.zero_duration(p).to_vec();
    source.extend([[s, p, a], [s, p, b], [q, c.range, string], [s, q, term]]);
    let outcome = c.decide(source, [[s, q, term]], &DURATIONS).await;
    assert!(
        restricted(
            &outcome,
            Rdfs12FragmentRestriction::DatatypeRestrictedExtension
        ),
        "{outcome:?}"
    );
}

// Exhausted bounds are errors, never verdicts.
#[tokio::test]
async fn exhausted_value_bounds_are_errors() {
    for (limits, resources) in [(models(16, 3), false), (models(2, 256), true)] {
        let mut c = Case::new();
        let [p, s, e, a, b, d] = c.names(["p", "s", "e", "a", "b", "d"]);
        let x = c.blank("x");
        let boolean = c.xsd(Xd::Boolean);
        let source = [
            [p, c.range, boolean],
            [s, p, a],
            [s, p, b],
            [s, p, d],
            [a, e, b],
            [b, e, d],
            [d, e, a],
        ];
        let error = c
            .attempt(source, [[x, e, x]], &[Xd::Boolean], limits)
            .await
            .unwrap_err();
        assert!(
            match error {
                Rdfs12FragmentError::ValueModels(ValueModelError::ResourceLimit) => resources,
                Rdfs12FragmentError::ValueModels(ValueModelError::ModelLimit) => !resources,
                _ => false,
            },
            "{error:?}"
        );
    }
}
