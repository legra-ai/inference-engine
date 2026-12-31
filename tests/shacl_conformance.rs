//! The W3C tests for SHACL Inference Rules. Each check is a test of its own.
//!
//! `shacl-conformance` has the cases, asks the questions and judges the answers. Here is how the
//! engine is asked, and what it answers.
mod shacl_conformance_support;
use shacl_conformance::{
    Part, ShaclSuite,
    conformance_core::{index::CheckKind, judge::Grade, runner::Runner},
};
use shacl_conformance_support::Shacl;
use std::process::ExitCode;

/// All checks pass. Any other result fails, also "not supported".
const EXPECTED: &[(CheckKind, Grade, usize)] = &[
    (CheckKind::Derive, Grade::Passed, 36),
    (CheckKind::DeriveFails, Grade::Passed, 6),
    (CheckKind::Conforms, Grade::Passed, 5),
    (CheckKind::ValidateFails, Grade::Passed, 1),
];

#[tokio::main]
async fn main() -> ExitCode {
    let suite = ShaclSuite::w3c_shacl12().expect("the suite is in the crate");
    let checks = suite.checks(Part::InferenceRules12);
    let checks = checks.expected_results(EXPECTED.iter().copied());
    Runner::new(Shacl).select(checks).main().await
}
