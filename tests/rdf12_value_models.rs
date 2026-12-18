//! RDF-regime countermodels in which resources denote literal values.
//!
//! Each case is a W3C-style positive or negative entailment test of RDF 1.2
//! D-entailment with an explicitly selected datatype map.
#[allow(dead_code)]
mod source_support;
use inference_engine::{
    entailment::{
        EntailmentLimits, NumericValueLimits, Rdf12Entailment, Rdf12EntailmentConfig,
        Rdf12EntailmentError, Rdf12EntailmentOutcome, Rdf12Refutation, Rdf12SelectedMap,
        ValueModelError, ValueModelLimits,
    },
    reasoning::{LiteralRuleSelection, Rdf12SourceDiagnostic, ReasoningStore},
};
use iri_rfc3987::Iri;
use rdf_reasoning::{RdfMappedDatatype as M, RdfSelectedDatatype as N, XsdDatatype as D};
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
fn map(selected: &[D], models: u64) -> Rdf12SelectedMap {
    let selected: Vec<_> = selected.iter().map(|d| N::Xsd(*d)).collect();
    Rdf12SelectedMap::new(
        LiteralRuleSelection::new(&selected),
        NumericValueLimits::new(4096, 1_000_000).unwrap(),
        NonZeroU64::new(1_000_000).unwrap(),
        ValueModelLimits::new(
            NonZeroU32::new(64).unwrap(),
            NonZeroU32::new(64).unwrap(),
            NonZeroU64::new(models).unwrap(),
            NonZeroU64::new(10_000).unwrap(),
        ),
    )
}
fn typed(f: &mut Fixture, datatype: D, lexical: &str) -> u64 {
    let iri = Iri::parse_owned(datatype.iri().to_owned()).unwrap();
    let l = Literal::typed(String::new(), iri).unwrap();
    f.literal_metadata(lexical, l.metadata().clone())
}
fn class(f: &mut Fixture, datatype: D) -> u64 {
    f.iri(datatype.iri())
}
type Decision = Result<Rdf12EntailmentOutcome<u64>, Rdf12EntailmentError<u64, std::io::Error>>;
async fn run(
    f: &mut Fixture,
    selected: Option<(&[D], u64)>,
    source: impl IntoIterator<Item = [u64; 3]>,
    target: impl IntoIterator<Item = [u64; 3]>,
) -> (Decision, Diagnostics) {
    f.store.inner.asserted.extend(source);
    let target = MemoryStore::new(target).snapshot().await.unwrap();
    let mut diagnostics = Diagnostics::default();
    let mut engine = Rdf12Entailment::new(settings());
    if let Some((selected, models)) = selected {
        engine = engine.with_selected(map(selected, models));
    }
    let outcome = engine
        .run(&mut f.store, &target, &f.access, &mut diagnostics)
        .await;
    (outcome, diagnostics)
}
async fn decide(
    f: &mut Fixture,
    selected: &[D],
    source: impl IntoIterator<Item = [u64; 3]>,
    target: impl IntoIterator<Item = [u64; 3]>,
) -> Rdf12EntailmentOutcome<u64> {
    run(f, Some((selected, 64)), source, target)
        .await
        .0
        .unwrap()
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
fn report(
    outcome: &Rdf12EntailmentOutcome<u64>,
) -> inference_engine::entailment::Rdf12SelectedReport {
    match outcome {
        Rdf12EntailmentOutcome::Entailed(report)
        | Rdf12EntailmentOutcome::NotEntailed { report, .. }
        | Rdf12EntailmentOutcome::Inconsistent(report) => report.selected,
        Rdf12EntailmentOutcome::Unsupported { .. } => panic!("no report"),
    }
}

// `ex:a a xsd:boolean` with both truth values named: `ex:a` is one of them.
#[tokio::test]
async fn boolean_resources_exhaust_the_two_truth_values() {
    let mut f = Fixture::new();
    let (s, t, p, a, ty) = (
        f.iri("urn:s"),
        f.iri("urn:t"),
        f.iri("urn:p"),
        f.iri("urn:a"),
        f.iri(TYPE),
    );
    let boolean = class(&mut f, D::Boolean);
    let (yes, no) = (
        typed(&mut f, D::Boolean, "true"),
        typed(&mut f, D::Boolean, "0"),
    );
    let x = f.blank(1, "x").unwrap();
    let source = [[s, p, a], [a, ty, boolean], [t, p, yes], [t, p, no]];
    let outcome = decide(&mut f, &[D::Boolean], source, [[t, p, x], [s, p, x]]).await;
    assert_eq!(entailed(&outcome), Some(true), "{outcome:?}");
    let selected = report(&outcome);
    assert_eq!((selected.constrained, selected.models), (1, 2));

    // Negative: with only `true` named, `ex:a` may be false.
    let mut g = Fixture::new();
    let (s, t, p, a, ty) = (
        g.iri("urn:s"),
        g.iri("urn:t"),
        g.iri("urn:p"),
        g.iri("urn:a"),
        g.iri(TYPE),
    );
    let boolean = class(&mut g, D::Boolean);
    let yes = typed(&mut g, D::Boolean, "true");
    let x = g.blank(1, "x").unwrap();
    let source = [[s, p, a], [a, ty, boolean], [t, p, yes]];
    let outcome = decide(&mut g, &[D::Boolean], source, [[t, p, x], [s, p, x]]).await;
    assert_eq!(entailed(&outcome), Some(false), "{outcome:?}");
}

// Resources sharing a one-value region are equal even when no literal names
// that value; three booleans force no particular equality.
#[tokio::test]
async fn finite_regions_force_only_unavoidable_equalities() {
    let mut z = Fixture::new();
    let (s, ty) = (z.iri("urn:s"), z.iri(TYPE));
    let (a, b, qa, qb) = (
        z.iri("urn:a"),
        z.iri("urn:b"),
        z.iri("urn:qa"),
        z.iri("urn:qb"),
    );
    let (ym, dt) = (
        class(&mut z, D::YearMonthDuration),
        class(&mut z, D::DayTimeDuration),
    );
    let x = z.blank(1, "x").unwrap();
    let source = [
        [a, ty, ym],
        [a, ty, dt],
        [b, ty, ym],
        [b, ty, dt],
        [s, qa, a],
        [s, qb, b],
    ];
    let outcome = decide(
        &mut z,
        &[D::YearMonthDuration, D::DayTimeDuration],
        source,
        [[s, qa, x], [s, qb, x]],
    )
    .await;
    assert_eq!(entailed(&outcome), Some(true), "a = b = PT0S: {outcome:?}");

    let mut f = Fixture::new();
    let (s, ty) = (f.iri("urn:s"), f.iri(TYPE));
    let (a, b, c) = (f.iri("urn:a"), f.iri("urn:b"), f.iri("urn:c"));
    let (qa, qb, qc) = (f.iri("urn:qa"), f.iri("urn:qb"), f.iri("urn:qc"));
    let boolean = class(&mut f, D::Boolean);
    let x = f.blank(1, "x").unwrap();
    let source = [
        [a, ty, boolean],
        [b, ty, boolean],
        [c, ty, boolean],
        [s, qa, a],
        [s, qb, b],
        [s, qc, c],
    ];
    // Some value is the object of two of the three properties.
    let pairs = [[s, qa, x], [s, qb, x]];
    let outcome = decide(&mut f, &[D::Boolean], source, pairs).await;
    assert_eq!(
        entailed(&outcome),
        Some(false),
        "a=b is not forced: {outcome:?}"
    );
    assert!(report(&outcome).models >= 2);

    // With the predicates as the typed resources: `ex:a` and `ex:b` are equal
    // when both denote the same truth value, which is not forced either.
    let mut g = Fixture::new();
    let (s, o, ty) = (g.iri("urn:s"), g.iri("urn:o"), g.iri(TYPE));
    let (a, b) = (g.iri("urn:a"), g.iri("urn:b"));
    let boolean = class(&mut g, D::Boolean);
    let yes = typed(&mut g, D::Boolean, "true");
    let no = typed(&mut g, D::Boolean, "false");
    let source = [
        [a, ty, boolean],
        [b, ty, boolean],
        [s, a, o],
        [s, o, yes],
        [s, o, no],
    ];
    let outcome = decide(&mut g, &[D::Boolean], source, [[s, b, o]]).await;
    assert_eq!(entailed(&outcome), Some(false), "{outcome:?}");
}

// `byte` ∩ `unsignedByte` = 0..127 is nonempty; `negativeInteger` ∩
// `nonNegativeInteger` is empty.
#[tokio::test]
async fn target_blanks_need_a_common_value() {
    let mut f = Fixture::new();
    let (s, p, ty) = (f.iri("urn:s"), f.iri("urn:p"), f.iri(TYPE));
    let (byte, unsigned) = (class(&mut f, D::Byte), class(&mut f, D::UnsignedByte));
    let x = f.blank(1, "x").unwrap();
    let outcome = decide(
        &mut f,
        &[D::Byte, D::UnsignedByte],
        [[s, p, s]],
        [[x, ty, byte], [x, ty, unsigned]],
    )
    .await;
    assert_eq!(entailed(&outcome), Some(true), "{outcome:?}");

    let mut g = Fixture::new();
    let (s, p, ty) = (g.iri("urn:s"), g.iri("urn:p"), g.iri(TYPE));
    let negative = class(&mut g, D::NegativeInteger);
    let natural = class(&mut g, D::NonNegativeInteger);
    let x = g.blank(1, "x").unwrap();
    let outcome = decide(
        &mut g,
        &[D::NegativeInteger, D::NonNegativeInteger],
        [[s, p, s]],
        [[x, ty, negative], [x, ty, natural]],
    )
    .await;
    assert_eq!(entailed(&outcome), Some(false), "{outcome:?}");
}

// A source resource in two overlapping datatypes lies in their intersection,
// and so in every datatype containing it.
#[tokio::test]
async fn typed_resources_are_members_of_containing_datatypes() {
    let mut f = Fixture::new();
    let (a, ty) = (f.iri("urn:a"), f.iri(TYPE));
    let (byte, unsigned, short) = (
        class(&mut f, D::Byte),
        class(&mut f, D::UnsignedByte),
        class(&mut f, D::Short),
    );
    let positive = class(&mut f, D::NonNegativeInteger);
    let selected = [D::Byte, D::UnsignedByte, D::Short, D::NonNegativeInteger];
    let source = [[a, ty, byte], [a, ty, unsigned]];
    let outcome = decide(
        &mut f,
        &selected,
        source,
        [[a, ty, short], [a, ty, positive]],
    )
    .await;
    assert_eq!(entailed(&outcome), Some(true), "{outcome:?}");

    let mut g = Fixture::new();
    let (a, ty) = (g.iri("urn:a"), g.iri(TYPE));
    let (byte, short) = (class(&mut g, D::Byte), class(&mut g, D::Short));
    let outcome = decide(
        &mut g,
        &[D::Byte, D::Short],
        [[a, ty, short]],
        [[a, ty, byte]],
    )
    .await;
    assert_eq!(entailed(&outcome), Some(false), "{outcome:?}");
}

// A resource whose datatypes share exactly one value denotes that named value.
#[tokio::test]
async fn singleton_intersections_equal_named_literal_values() {
    let mut f = Fixture::new();
    let (s, p, a, ty) = (f.iri("urn:s"), f.iri("urn:p"), f.iri("urn:a"), f.iri(TYPE));
    let (ym, dt) = (
        class(&mut f, D::YearMonthDuration),
        class(&mut f, D::DayTimeDuration),
    );
    let zero = typed(&mut f, D::Duration, "P0Y");
    let selected = [D::Duration, D::YearMonthDuration, D::DayTimeDuration];
    let source = [[s, p, a], [a, ty, ym], [a, ty, dt]];
    let outcome = decide(&mut f, &selected, source, [[s, p, zero]]).await;
    assert_eq!(entailed(&outcome), Some(true), "{outcome:?}");

    let mut g = Fixture::new();
    let (s, p, a, ty) = (g.iri("urn:s"), g.iri("urn:p"), g.iri("urn:a"), g.iri(TYPE));
    let (nonpositive, nonnegative) = (
        class(&mut g, D::NonPositiveInteger),
        class(&mut g, D::NonNegativeInteger),
    );
    let (zero, one) = (
        typed(&mut g, D::Integer, "-0"),
        typed(&mut g, D::Integer, "1"),
    );
    let selected = [D::Integer, D::NonPositiveInteger, D::NonNegativeInteger];
    let source = [[s, p, a], [a, ty, nonpositive], [a, ty, nonnegative]];
    let outcome = decide(&mut g, &selected, source, [[s, p, zero]]).await;
    assert_eq!(entailed(&outcome), Some(true), "{outcome:?}");
    let mut h = Fixture::new();
    let (s, p, a, ty) = (h.iri("urn:s"), h.iri("urn:p"), h.iri("urn:a"), h.iri(TYPE));
    let (nonpositive, nonnegative) = (
        class(&mut h, D::NonPositiveInteger),
        class(&mut h, D::NonNegativeInteger),
    );
    let one = {
        let _ = one;
        typed(&mut h, D::Integer, "1")
    };
    let source = [[s, p, a], [a, ty, nonpositive], [a, ty, nonnegative]];
    let outcome = decide(&mut h, &selected, source, [[s, p, one]]).await;
    assert_eq!(entailed(&outcome), Some(false), "{outcome:?}");
}

// `integer` with `negativeInteger` and `nonNegativeInteger` selected: every
// integer is in one of the two, so a typed integer is split by case analysis.
#[tokio::test]
async fn integers_without_a_minimal_region_split_into_cases() {
    let mut f = Fixture::new();
    let (s, p, a, ty) = (f.iri("urn:s"), f.iri("urn:p"), f.iri("urn:a"), f.iri(TYPE));
    let integer = class(&mut f, D::Integer);
    let (negative, natural) = (
        class(&mut f, D::NegativeInteger),
        class(&mut f, D::NonNegativeInteger),
    );
    let selected = [D::Integer, D::NegativeInteger, D::NonNegativeInteger];
    let x = f.blank(1, "x").unwrap();
    let source = [[s, p, a], [a, ty, integer]];
    let outcome = decide(&mut f, &selected, source, [[s, p, x], [x, ty, natural]]).await;
    assert_eq!(entailed(&outcome), Some(false), "{outcome:?}");
    assert_eq!(report(&outcome).constrained, 1);
    let _ = negative;
}

#[tokio::test]
async fn datatype_iris_never_denote_literal_values() {
    let mut f = Fixture::new();
    let (s, ty) = (f.iri("urn:s"), f.iri(TYPE));
    let (integer, boolean) = (class(&mut f, D::Integer), class(&mut f, D::Boolean));
    let (outcome, diagnostics) = run(
        &mut f,
        Some((&[D::Integer, D::Boolean], 64)),
        [[integer, ty, boolean]],
        [[s, ty, s]],
    )
    .await;
    assert!(
        matches!(outcome, Ok(Rdf12EntailmentOutcome::Inconsistent(_))),
        "{outcome:?}"
    );
    assert!(matches!(
        diagnostics.0.as_slice(),
        [Rdf12SourceDiagnostic::DatatypeAsValue {
            datatype: M::Selected(N::Xsd(D::Boolean)),
            ..
        }]
    ));
    // Under the mandatory map too.
    let mut g = Fixture::new();
    let (s, ty) = (g.iri("urn:s"), g.iri(TYPE));
    let string = g.iri(XSD_STRING);
    let (outcome, _) = run(&mut g, None, [[string, ty, string]], [[s, ty, s]]).await;
    assert!(
        matches!(outcome, Ok(Rdf12EntailmentOutcome::Inconsistent(_))),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn disjoint_typings_are_inconsistent() {
    let mut f = Fixture::new();
    let (a, ty) = (f.iri("urn:a"), f.iri(TYPE));
    let (byte, positive) = (
        class(&mut f, D::NegativeInteger),
        class(&mut f, D::UnsignedByte),
    );
    let (outcome, diagnostics) = run(
        &mut f,
        Some((&[D::NegativeInteger, D::UnsignedByte], 64)),
        [[a, ty, byte], [a, ty, positive]],
        [[a, ty, a]],
    )
    .await;
    assert!(
        matches!(outcome, Ok(Rdf12EntailmentOutcome::Inconsistent(_))),
        "{outcome:?}"
    );
    assert!(!diagnostics.0.is_empty());
}

#[tokio::test]
async fn the_model_budget_is_an_error_never_a_verdict() {
    let mut f = Fixture::new();
    let (s, t, p, ty) = (f.iri("urn:s"), f.iri("urn:t"), f.iri("urn:p"), f.iri(TYPE));
    let (a, b) = (f.iri("urn:a"), f.iri("urn:b"));
    let boolean = class(&mut f, D::Boolean);
    let (yes, no) = (
        typed(&mut f, D::Boolean, "true"),
        typed(&mut f, D::Boolean, "false"),
    );
    let x = f.blank(1, "x").unwrap();
    let source = [
        [s, p, a],
        [s, p, b],
        [a, ty, boolean],
        [b, ty, boolean],
        [t, p, yes],
        [t, p, no],
    ];
    let (outcome, _) = run(
        &mut f,
        Some((&[D::Boolean], 2)),
        source,
        [[t, p, x], [s, p, x]],
    )
    .await;
    assert!(
        matches!(
            outcome,
            Err(Rdf12EntailmentError::ValueModels(
                ValueModelError::ModelLimit
            ))
        ),
        "{outcome:?}"
    );
}
