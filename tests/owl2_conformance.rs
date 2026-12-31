//! The approved W3C test cases of OWL 2 that have profile RL and the RDF-Based Semantics. Each check is a test of its own.
//!
//! `owl2-conformance` has the cases, asks the questions and judges the answers. Here is how the
//! engine is asked, and what it answers. `owl2_command.rs` asks the command.
mod owl2_conformance_support;
use owl2_conformance::{
    W3c,
    conformance_core::{
        index::CheckKind,
        judge::{ErratumAnswer, Grade},
        known::KnownFailures,
        runner::Runner,
    },
};
use owl2_conformance_support::Owl2Rl;
use std::process::ExitCode;

/// Any other result fails. Nine more entailments are not found: `known-failures.toml` names them.
/// Seven do not follow, although the W3C says so, and the engine must not find them.
const EXPECTED: &[(CheckKind, Grade, usize)] = &[
    (CheckKind::Consistent, Grade::PassedNothingFound, 54),
    (CheckKind::Inconsistent, Grade::Passed, 14),
    (CheckKind::Entails, Grade::Passed, 10),
    (
        CheckKind::Entails,
        Grade::Erratum(ErratumAnswer::AsCorrected),
        7,
    ),
    (CheckKind::NotEntails, Grade::PassedNothingFound, 4),
];

#[tokio::main]
async fn main() -> ExitCode {
    let suite = W3c::open().expect("the suite is in the crate");
    let known = include_str!("owl2_conformance_support/known-failures.toml");
    let known = KnownFailures::from_toml(known).expect("the known failures can be read");
    let checks = suite.rl_with_rdf_based_semantics().known_failures(known);
    let checks = checks.expected_results(EXPECTED.iter().copied());
    Runner::new(Owl2Rl).select(checks).main().await
}
