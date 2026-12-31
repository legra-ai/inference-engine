//! The W3C tests for SHACL: Core, SPARQL and Inference Rules. Each check is a test of its own.
//!
//! `shacl-conformance` has the cases, asks the questions and judges the answers. Here is how the
//! engine is asked, and what it answers. `shacl_command.rs` asks the command.
mod shacl_conformance_support;
use shacl_conformance::{
    Part, ShaclSuite,
    conformance_core::{
        index::CheckKind,
        judge::{ErratumAnswer, Grade},
        known::KnownFailures,
        runner::{Runner, Selection},
    },
};
use shacl_conformance_support::Shacl;
use std::process::ExitCode;

/// How many checks have which result. Any other result fails, also "not supported".
type Expected = &'static [(CheckKind, Grade, usize)];

/// The suite for SHACL 1.0. The engine follows 1.2, so three queries that 1.0 forbids have an
/// answer: `known-failures.toml` names them.
const OLDER: &[(Part, Expected)] = &[
    (
        Part::Core10,
        &[
            (CheckKind::Conforms, Grade::Passed, 4),
            (CheckKind::Violates, Grade::Passed, 92),
            // Their path has two meanings. `shacl_command.rs` has the one that the engine takes.
            (
                CheckKind::Violates,
                Grade::Erratum(ErratumAnswer::NoRightAnswer),
                2,
            ),
        ],
    ),
    (
        Part::Sparql10,
        &[
            (CheckKind::Violates, Grade::Passed, 15),
            // `$shapesGraph`, which SHACL 1.0 makes optional and 1.2 no longer has.
            (CheckKind::Violates, Grade::Unsupported, 1),
            (CheckKind::ValidateFails, Grade::Passed, 4),
        ],
    ),
];
const NEWER: &[(Part, Expected)] = &[
    (
        Part::Core12,
        &[
            (CheckKind::Conforms, Grade::Passed, 10),
            (CheckKind::Violates, Grade::Passed, 164),
        ],
    ),
    (
        Part::SparqlValidation12,
        &[
            (CheckKind::Conforms, Grade::Passed, 22),
            (CheckKind::Violates, Grade::Passed, 54),
            (CheckKind::ValidateFails, Grade::Passed, 13),
        ],
    ),
    (
        Part::SparqlNodeExpr12,
        &[
            (CheckKind::Conforms, Grade::Passed, 1),
            (CheckKind::Violates, Grade::Passed, 4),
        ],
    ),
    // Functions that a shapes graph declares. docs/conformance.md explains each case.
    (
        Part::SparqlFunctions12,
        &[(CheckKind::Violates, Grade::Unsupported, 5)],
    ),
    (
        Part::InferenceRules12,
        &[
            (CheckKind::Derive, Grade::Passed, 36),
            (CheckKind::DeriveFails, Grade::Passed, 6),
            (CheckKind::Conforms, Grade::Passed, 5),
            (CheckKind::ValidateFails, Grade::Passed, 1),
        ],
    ),
];

fn selections(
    suite: &ShaclSuite,
    parts: &'static [(Part, Expected)],
) -> impl Iterator<Item = (Part, Selection)> {
    parts.iter().map(|(part, expected)| {
        let checks = suite.checks(*part);
        (*part, checks.expected_results(expected.iter().copied()))
    })
}

#[tokio::main]
async fn main() -> ExitCode {
    let older = ShaclSuite::w3c_shacl10().expect("the suite is in the crate");
    let newer = ShaclSuite::w3c_shacl12().expect("the suite is in the crate");
    let known = include_str!("shacl_conformance_support/known-failures.toml");
    let known = KnownFailures::from_toml(known).expect("the known failures can be read");
    let mut runner = Runner::new(Shacl);
    for (part, checks) in selections(&older, OLDER).chain(selections(&newer, NEWER)) {
        runner = runner.select(match part {
            Part::Sparql10 => checks.known_failures(known.clone()),
            _ => checks,
        });
    }
    runner.main().await
}
