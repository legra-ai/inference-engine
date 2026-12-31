//! The W3C tests for RDF 1.1 and RDF 1.2 Semantics, under RDF 1.2. Each check is a test of its own.
//!
//! `rdfs-conformance` has the cases, asks the questions and judges the answers. Here is how the
//! library is asked. `rdfs_closure_conformance.rs` asks another procedure about the same.
#[allow(dead_code, reason = "the closure is in another test")]
mod rdfs_conformance_support;
use rdfs_conformance::{
    EntailmentSuite, Regime, Version,
    conformance_core::{index::CheckKind, judge::Grade, runner::Runner},
};
use rdfs_conformance_support::decision::Decisions;
use std::process::ExitCode;

const fn passed(kind: CheckKind, checks: usize) -> (CheckKind, Grade, usize) {
    (kind, Grade::Passed, checks)
}
/// Any other result fails, also "not supported".
const RDF11_SIMPLE: &[(CheckKind, Grade, usize)] = &[
    passed(CheckKind::Entails, 1),
    passed(CheckKind::NotEntails, 4),
];
const RDF11_RDF: &[(CheckKind, Grade, usize)] = &[
    passed(CheckKind::Entails, 10),
    passed(CheckKind::NotEntails, 9),
];
const RDF11_RDFS: &[(CheckKind, Grade, usize)] = &[
    passed(CheckKind::Entails, 7),
    passed(CheckKind::NotEntails, 7),
    passed(CheckKind::Consistent, 3),
    passed(CheckKind::Inconsistent, 7),
];
const RDF12_SIMPLE: &[(CheckKind, Grade, usize)] = &[
    passed(CheckKind::Entails, 14),
    passed(CheckKind::NotEntails, 4),
];
/// The W3C calls this simple too, but it is about the value of a number.
const RDF12_DATATYPES: &[(CheckKind, Grade, usize)] = &[passed(CheckKind::Entails, 1)];
const RDF12_RDF: &[(CheckKind, Grade, usize)] = &[
    passed(CheckKind::Entails, 3),
    passed(CheckKind::NotEntails, 4),
    passed(CheckKind::Inconsistent, 1),
];
const RDF12_RDFS: &[(CheckKind, Grade, usize)] = &[passed(CheckKind::Entails, 2)];

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let rdf11 = EntailmentSuite::w3c_rdf11().expect("the suite is in the crate");
    let rdf12 = EntailmentSuite::w3c_rdf12().expect("the suite is in the crate");
    let selections = [
        (&rdf11, Regime::Simple, RDF11_SIMPLE),
        (&rdf11, Regime::Rdf, RDF11_RDF),
        (&rdf11, Regime::Rdfs, RDF11_RDFS),
        (&rdf12, Regime::Simple, RDF12_SIMPLE),
        (&rdf12, Regime::Datatypes, RDF12_DATATYPES),
        (&rdf12, Regime::Rdf, RDF12_RDF),
        (&rdf12, Regime::Rdfs, RDF12_RDFS),
    ];
    let selections = selections.map(|(suite, regime, expected)| {
        let checks = suite.checks(regime, Version::Rdf12);
        checks.expected_results(expected.iter().copied())
    });
    let runner = Runner::new(Decisions::BothAnswer);
    selections
        .into_iter()
        .fold(runner, Runner::select)
        .main()
        .await
}
