//! The cases of `rdfs-conformance` itself, about each rule of RDF and RDFS, under RDF 1.2. Each check
//! is a test of its own.
//!
//! `rdfs_closure_conformance.rs` asks another procedure about the same.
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
/// The procedures have no answer to these, and say so.
const fn open(kind: CheckKind, checks: usize) -> (CheckKind, Grade, usize) {
    (kind, Grade::Unsupported, checks)
}
/// Any other result fails. No procedure is about contradictions here, since there are none.
const SIMPLE: &[(CheckKind, Grade, usize)] = &[
    passed(CheckKind::Entails, 2),
    passed(CheckKind::NotEntails, 3),
    open(CheckKind::Consistent, 5),
];
const RDF: &[(CheckKind, Grade, usize)] = &[
    passed(CheckKind::Entails, 30),
    open(CheckKind::Entails, 3),
    passed(CheckKind::NotEntails, 15),
    passed(CheckKind::Consistent, 46),
    open(CheckKind::Consistent, 4),
    passed(CheckKind::Inconsistent, 4),
];
const RDFS: &[(CheckKind, Grade, usize)] = &[
    passed(CheckKind::Entails, 51),
    open(CheckKind::Entails, 4),
    passed(CheckKind::NotEntails, 15),
    open(CheckKind::NotEntails, 9),
    passed(CheckKind::Consistent, 63),
    open(CheckKind::Consistent, 20),
    passed(CheckKind::Inconsistent, 3),
    open(CheckKind::Inconsistent, 2),
];

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let suite = EntailmentSuite::rules().expect("the suite is in the crate");
    let selections = [
        (Regime::Simple, SIMPLE),
        (Regime::Rdf, RDF),
        (Regime::Rdfs, RDFS),
    ];
    let selections = selections.map(|(regime, expected)| {
        let checks = suite.checks(regime, Version::Rdf12);
        checks.expected_results(expected.iter().copied())
    });
    let runner = Runner::new(Decisions::OneAnswers);
    selections
        .into_iter()
        .fold(runner, Runner::select)
        .main()
        .await
}
