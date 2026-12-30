//! The W3C tests for SHACL Inference Rules. Each check is a test of its own.
//!
//! `shacl-conformance` has the cases, asks the questions and judges the answers. Here is how the
//! engine is asked, and what it answers.
mod shacl_conformance_support;
use shacl_conformance::{
    Part, ShaclSuite,
    conformance_core::{index::CheckKind, judge::Grade},
};
use shacl_conformance_support::{Shacl, conformance_support::Expected};
use std::process::ExitCode;

/// All checks pass.
const EXPECTED: Expected = Expected(&[
    (CheckKind::Derive, Grade::Passed, 36),
    (CheckKind::DeriveFails, Grade::Passed, 6),
    (CheckKind::Conforms, Grade::Passed, 5),
    (CheckKind::ValidateFails, Grade::Passed, 1),
]);

#[tokio::main]
async fn main() -> ExitCode {
    let suite = ShaclSuite::w3c_shacl12().expect("the suite is in the crate");
    let checks = suite.checks(Part::InferenceRules12);
    Expected::run(Shacl, [(checks, &EXPECTED)]).await
}
