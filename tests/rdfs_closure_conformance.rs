//! The W3C tests for RDF 1.1 and RDF 1.2 Semantics and the cases of `rdfs-conformance` itself, through
//! everything that follows in RDFS.
//!
//! What follows from a graph with less meaning also follows in RDFS, so these cases take part. That
//! something doesn't follow says nothing about RDFS, so these don't.
#[allow(dead_code, reason = "the decisions are in another test")]
mod rdfs_conformance_support;
use rdfs_conformance::{
    EntailmentSuite, Regime, Version,
    conformance_core::{index::CheckKind, judge::Grade, known::KnownFailures, runner::Runner},
};
use rdfs_conformance_support::closure::Closure;
use std::process::ExitCode;

/// Any other result fails, also "not supported".
const RDF11_SIMPLE: &[(CheckKind, Grade, usize)] = &[(CheckKind::Entails, Grade::Passed, 1)];
const RDF11_RDF: &[(CheckKind, Grade, usize)] = &[(CheckKind::Entails, Grade::Passed, 10)];
const RDF11_RDFS: &[(CheckKind, Grade, usize)] = &[
    (CheckKind::Entails, Grade::Passed, 7),
    (CheckKind::NotEntails, Grade::PassedNothingFound, 7),
    (CheckKind::Consistent, Grade::PassedNothingFound, 3),
    (CheckKind::Inconsistent, Grade::Passed, 7),
];
const RDF12_RDFS: &[(CheckKind, Grade, usize)] = &[(CheckKind::Entails, Grade::Passed, 2)];
/// Nine more entailments are not found: `not-in-the-closure.toml` and the other list name them.
const RULES_SIMPLE: &[(CheckKind, Grade, usize)] = &[(CheckKind::Entails, Grade::Passed, 2)];
const RULES_RDF: &[(CheckKind, Grade, usize)] = &[
    (CheckKind::Entails, Grade::Passed, 29),
    (CheckKind::Inconsistent, Grade::Passed, 4),
];
const RULES_RDFS: &[(CheckKind, Grade, usize)] = &[
    (CheckKind::Entails, Grade::Passed, 50),
    (CheckKind::NotEntails, Grade::PassedNothingFound, 24),
    (CheckKind::Consistent, Grade::PassedNothingFound, 83),
    (CheckKind::Inconsistent, Grade::Passed, 5),
];

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let rdf11 = EntailmentSuite::w3c_rdf11().expect("the suite is in the crate");
    let rdf12 = EntailmentSuite::w3c_rdf12().expect("the suite is in the crate");
    let rules = EntailmentSuite::rules().expect("the suite is in the crate");
    let [of_rdf, of_rdfs] = [
        include_str!("rdfs_conformance_support/not-in-the-closure-for-rdf.toml"),
        include_str!("rdfs_conformance_support/not-in-the-closure.toml"),
    ]
    .map(|known| KnownFailures::from_toml(known).expect("the known failures can be read"));
    let weaker = |suite: &EntailmentSuite, regime| {
        let checks = suite.checks(regime, Version::Rdf12);
        checks.kinds([CheckKind::Entails, CheckKind::Inconsistent])
    };
    let selections = [
        (weaker(&rdf11, Regime::Simple), RDF11_SIMPLE),
        (weaker(&rdf11, Regime::Rdf), RDF11_RDF),
        (rdf11.checks(Regime::Rdfs, Version::Rdf12), RDF11_RDFS),
        (rdf12.checks(Regime::Rdfs, Version::Rdf12), RDF12_RDFS),
        (weaker(&rules, Regime::Simple), RULES_SIMPLE),
        (
            weaker(&rules, Regime::Rdf).known_failures(of_rdf),
            RULES_RDF,
        ),
        (
            rules
                .checks(Regime::Rdfs, Version::Rdf12)
                .known_failures(of_rdfs),
            RULES_RDFS,
        ),
    ];
    let selections =
        selections.map(|(checks, expected)| checks.expected_results(expected.iter().copied()));
    let runner = Runner::new(Closure);
    selections
        .into_iter()
        .fold(runner, Runner::select)
        .main()
        .await
}
