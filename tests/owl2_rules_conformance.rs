//! The cases of `owl2-conformance` itself, about each rule of OWL 2 RL. Each check is a test of its own.
//!
//! `owl2_conformance.rs` asks the W3C test cases. They need only some of the rules.
mod owl2_conformance_support;
use owl2_conformance::{
    RlRules,
    conformance_core::{index::CheckKind, judge::Grade, known::KnownFailures, runner::Runner},
};
use owl2_conformance_support::Owl2Rl;
use std::process::ExitCode;

/// Any other result fails. Two more entailments are not found: `known-failures-of-rules.toml` names them.
const EXPECTED: &[(CheckKind, Grade, usize)] = &[
    (CheckKind::Consistent, Grade::PassedNothingFound, 132),
    (CheckKind::Inconsistent, Grade::Passed, 31),
    (CheckKind::Entails, Grade::Passed, 77),
    (CheckKind::NotEntails, Grade::PassedNothingFound, 37),
];

#[tokio::main]
async fn main() -> ExitCode {
    let suite = RlRules::open().expect("the suite is in the crate");
    let known = include_str!("owl2_conformance_support/known-failures-of-rules.toml");
    let known = KnownFailures::from_toml(known).expect("the known failures can be read");
    let checks = suite.all().known_failures(known);
    let checks = checks.expected_results(EXPECTED.iter().copied());
    Runner::new(Owl2Rl).select(checks).main().await
}
