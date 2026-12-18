//! Every selectable XSD family, `rdf:XMLLiteral` and `rdf:JSON`: exact value identities.
#[allow(dead_code)]
mod source_support;
use inference_engine::entailment::{
    EntailmentLimits, NumericProofOutcome, NumericProofSearch, NumericValueLimits,
    Rdfs12FragmentEntailment, Rdfs12FragmentLimits, Rdfs12FragmentOutcome,
    Rdfs12FragmentRefutation, Rdfs12FragmentRestriction,
};
use inference_engine::reasoning::{LiteralRuleSelection, ReasoningStore};
use iri_rfc3987::Iri;
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as D};
use rdf_structural_model::Literal;
use source_support::{Fixture, MemoryStore};
use std::num::{NonZeroU32, NonZeroU64};

const STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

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
fn all() -> LiteralRuleSelection {
    LiteralRuleSelection::new(&N::ALL)
}
async fn proved(f: &Fixture, s: [u64; 3], t: [u64; 3], selected: LiteralRuleSelection) -> bool {
    let source = MemoryStore::new([s]).snapshot().await.unwrap();
    let target = MemoryStore::new([t]).snapshot().await.unwrap();
    match NumericProofSearch::new(selected, limits(), values())
        .check(&source, &target, &f.access)
        .await
        .unwrap()
    {
        NumericProofOutcome::Proved(_) => true,
        NumericProofOutcome::Unsupported(_) => false,
    }
}
async fn decide(
    f: &Fixture,
    s: [u64; 3],
    t: [u64; 3],
    selected: LiteralRuleSelection,
) -> Rdfs12FragmentOutcome<u64> {
    let config = source_support::config();
    let source = MemoryStore::new([s]).snapshot().await.unwrap();
    let target = MemoryStore::new([t]).snapshot().await.unwrap();
    Rdfs12FragmentEntailment::new(Rdfs12FragmentLimits::new(
        config.traversal,
        limits(),
        config.iri_bytes,
    ))
    .check_numeric(&source, &target, &f.access, selected, values())
    .await
    .unwrap()
}

// (source datatype, source form, target datatype, target form, same value)
const CASES: &[(D, &str, D, &str, bool)] = &[
    (D::Byte, "01", D::Integer, "1", true),
    (
        D::UnsignedLong,
        "18446744073709551615",
        D::Decimal,
        "18446744073709551615.0",
        true,
    ),
    (D::PositiveInteger, "7", D::NonNegativeInteger, "+7", true),
    (D::NegativeInteger, "-1", D::Short, "-1", true),
    (D::Long, "1", D::Float, "1", false),
    (D::Boolean, "1", D::Boolean, "true", true),
    (D::Boolean, "0", D::Boolean, "true", false),
    (D::Boolean, "1", D::Integer, "1", false),
    (D::Token, "a", D::NcName, "a", true),
    (D::Language, "en", D::NmToken, "en", true),
    (D::Name, "a", D::AnyUri, "a", false),
    (D::HexBinary, "0a", D::HexBinary, "0A", true),
    (D::HexBinary, "00", D::Base64Binary, "AA==", false),
    (D::Base64Binary, "AA==", D::Base64Binary, "AA ==", true),
    (D::YearMonthDuration, "P1Y", D::Duration, "P12M", true),
    (
        D::DayTimeDuration,
        "PT0S",
        D::YearMonthDuration,
        "P0M",
        true,
    ),
    (D::DayTimeDuration, "P1D", D::Duration, "PT24H", true),
    (D::Duration, "P1M", D::Duration, "P30D", false),
    (
        D::DateTimeStamp,
        "2000-01-01T00:00:00Z",
        D::DateTime,
        "2000-01-01T00:00:00+00:00",
        true,
    ),
    (
        D::DateTime,
        "2000-01-01T24:00:00",
        D::DateTime,
        "2000-01-02T00:00:00",
        true,
    ),
    (
        D::DateTime,
        "2000-01-01T12:00:00Z",
        D::DateTime,
        "2000-01-01T13:00:00+01:00",
        false,
    ),
    (D::Time, "12:00:00", D::Time, "12:00:00Z", false),
    (D::Time, "12:00:00.000", D::Time, "12:00:00", true),
    (D::Date, "2000-01-01", D::GYear, "2000", false),
    (D::GYearMonth, "2000-01", D::GYearMonth, "2000-01", true),
    (D::GMonth, "--01", D::GDay, "---01", false),
    (D::GMonthDay, "--02-29", D::GMonthDay, "--02-29", true),
];

#[tokio::test]
async fn every_family_compares_by_exact_xsd_value_identity() {
    for (sd, s, td, t, same) in CASES {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let source = literal(&mut f, sd.iri(), s);
        let target = literal(&mut f, td.iri(), t);
        let case = format!("{s}^^{sd:?} / {t}^^{td:?}");
        assert_eq!(
            proved(&f, [a, p, source], [a, p, target], all()).await,
            *same,
            "{case}"
        );
        let outcome = decide(&f, [a, p, source], [a, p, target], all()).await;
        if *same {
            assert!(
                matches!(outcome, Rdfs12FragmentOutcome::Entailed(_)),
                "{case}: {outcome:?}"
            );
        } else {
            assert!(
                matches!(
                    outcome,
                    Rdfs12FragmentOutcome::NotEntailed {
                        refutation: Rdfs12FragmentRefutation::OrdinaryProjection,
                        ..
                    }
                ),
                "{case}: {outcome:?}"
            );
        }
        // Without the selection, distinct terms stay distinct opaque denotations.
        if source != target {
            assert!(
                !proved(
                    &f,
                    [a, p, source],
                    [a, p, target],
                    LiteralRuleSelection::default()
                )
                .await
            );
        }
    }
}

#[tokio::test]
async fn selected_string_types_share_values_with_mandatory_xsd_string() {
    let mut f = Fixture::new();
    let a = f.iri("urn:a");
    let p = f.iri("urn:p");
    let token = literal(&mut f, D::Token.iri(), "a");
    let string = literal(&mut f, STRING, "a");
    let other = literal(&mut f, STRING, "b");
    let tokens = LiteralRuleSelection::new(&[N::Xsd(D::Token)]);
    assert!(proved(&f, [a, p, token], [a, p, string], tokens).await);
    assert!(proved(&f, [a, p, string], [a, p, token], tokens).await);
    assert!(!proved(&f, [a, p, other], [a, p, token], tokens).await);
    // A selection outside the string space leaves xsd:string literals by identity.
    let integers = LiteralRuleSelection::new(&[N::Xsd(D::Integer)]);
    assert!(!proved(&f, [a, p, token], [a, p, string], integers).await);
}

#[tokio::test]
async fn json_values_follow_rdf_12_json_identity() {
    for (s, t, same) in [
        ("{ \"a\":0, \"b\":1 }", "{ \"b\":1, \"a\":0 }", true),
        ("[ -0, 0 ]", "[ 0, -0 ]", false),
        ("0", "-0", false),
        ("9007199254740992.5", "9007199254740991.5", true),
        ("9007199254740990.5", "9007199254740991.5", false),
        ("1E400", "1E401", true),
    ] {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let source = literal(&mut f, N::JSON_IRI, s);
        let target = literal(&mut f, N::JSON_IRI, t);
        let json = LiteralRuleSelection::new(&[N::Json]);
        assert_eq!(
            proved(&f, [a, p, source], [a, p, target], json).await,
            same,
            "{s} / {t}"
        );
    }
}

#[tokio::test]
async fn ill_typed_selected_forms_and_finite_ranges_are_ill_typed() {
    for (d, s) in [
        (D::Byte, "128"),
        (D::UnsignedInt, "-1"),
        (D::Boolean, "yes"),
        (D::Date, "2001-02-29"),
        (D::DateTimeStamp, "2000-01-01T00:00:00"),
        (D::Language, "a b"),
        (D::HexBinary, "abc"),
        (D::DayTimeDuration, "P1Y"),
    ] {
        let mut f = Fixture::new();
        let a = f.iri("urn:a");
        let p = f.iri("urn:p");
        let bad = literal(&mut f, d.iri(), s);
        let good = f.iri("urn:b");
        assert!(
            matches!(
                decide(&f, [a, p, bad], [a, p, good], all()).await,
                Rdfs12FragmentOutcome::Unsupported {
                    restriction: Rdfs12FragmentRestriction::IllTypedLiteral,
                    ..
                }
            ),
            "{d:?} {s}"
        );
    }
}
