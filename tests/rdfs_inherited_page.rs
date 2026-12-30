//! `docs/rdfs-inherited.md` has a row for each W3C test for RDF 1.1 that runs.
use rdfs_conformance::{
    EntailmentSuite,
    conformance_core::index::{Case, CheckKind, Origin},
};
use std::collections::BTreeSet;

fn row(case: &Case) -> String {
    let [check] = &case.checks[..] else {
        panic!("{}: a W3C test asks one question", case.id);
    };
    let has = |name: &str| {
        check
            .profiles
            .iter()
            .any(|profile| profile.to_string() == name)
    };
    let regime = match () {
        () if has("rdf12-simple-entailment") => "simple",
        () if has("rdf12-rdf-entailment") => "RDF",
        () if has("rdfs12") => "RDFS",
        () => panic!("{}: another regime", case.id),
    };
    let approval = match case.origin {
        Origin::W3cApproved => "Approved",
        Origin::W3cDraft => "NotClassified",
        _ => panic!("{}: not from the W3C", case.id),
    };
    let (query, result) = match check.kind() {
        CheckKind::Consistent => ("Inconsistency", "consistent"),
        CheckKind::Inconsistent => ("Inconsistency", "inconsistent"),
        CheckKind::Entails => ("Graph", "entailed"),
        CheckKind::NotEntails => ("Graph", "not entailed"),
        other => panic!("{}: {other}", case.id),
    };
    format!(
        "| `{}` | {regime} | {approval} | {query} | Pass: {result} |",
        case.id
    )
}

#[test]
fn the_page_lists_each_test_and_its_result() {
    let suite = EntailmentSuite::w3c_rdf11().unwrap();
    let cases = &suite.suite().index().cases;
    let rows: BTreeSet<_> = cases.iter().map(row).collect();
    assert_eq!(rows.len(), 48);
    let page = include_str!("../docs/rdfs-inherited.md");
    // By line, because the line ends differ on Windows.
    let listed: Vec<_> = page
        .lines()
        .filter(|line| line.starts_with("| `"))
        .collect();
    assert_eq!(listed.len(), rows.len());
    let listed: BTreeSet<_> = listed.into_iter().map(str::to_owned).collect();
    assert_eq!(listed, rows);
}
