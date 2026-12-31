//! The W3C tests for SHACL node expressions. Each check is a test of its own.
//!
//! The engine has some of the expressions, for rules and constraints. `docs/cli.md` lists them.
mod shacl_conformance_support;
use shacl_conformance::{
    Part, ShaclSuite,
    conformance_core::{index::CheckKind, judge::Grade, runner::Runner},
};
use shacl_conformance_support::Shacl;
use std::process::ExitCode;

/// Any other result fails. An expression that the engine does not have is refused, and so is a
/// question that a rule cannot answer: how often a node is there, and in which order.
const EXPECTED: &[(CheckKind, Grade, usize)] = &[
    (CheckKind::Evaluate, Grade::Passed, 159),
    (CheckKind::Evaluate, Grade::Unsupported, 94),
    (CheckKind::EvaluateFails, Grade::Passed, 22),
    (CheckKind::EvaluateFails, Grade::Unsupported, 1),
    (CheckKind::Conforms, Grade::Passed, 1),
    (CheckKind::Violates, Grade::Passed, 6),
    (CheckKind::Violates, Grade::Unsupported, 1),
];

#[tokio::main]
async fn main() -> ExitCode {
    let suite = ShaclSuite::w3c_shacl12().expect("the suite is in the crate");
    let checks = suite.checks(Part::NodeExpr12);
    let checks = checks.expected_results(EXPECTED.iter().copied());
    Runner::new(Shacl).select(checks).main().await
}
