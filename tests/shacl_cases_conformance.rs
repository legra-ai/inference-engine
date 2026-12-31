//! The cases of `shacl-conformance` itself, and those of the DASH library that are about validation and
//! rules. Each check is a test of its own.
mod shacl_conformance_support;
use shacl_conformance::{
    Part, ShaclSuite,
    conformance_core::{index::CheckKind, judge::Grade, known::KnownFailures, runner::Runner},
};
use shacl_conformance_support::Shacl;
use std::process::ExitCode;

/// How many checks have which result. Any other result fails, also "not supported".
type Expected = &'static [(CheckKind, Grade, usize)];

/// The engine refuses back-references in a pattern on purpose: docs/adr/0025-shacl-validation.md.
const CASES: &[(Part, Expected, &str)] = &[
    (
        Part::Core10,
        &[
            (CheckKind::Conforms, Grade::Passed, 3),
            (CheckKind::Violates, Grade::Passed, 74),
            (CheckKind::Violates, Grade::Unsupported, 3),
        ],
        "",
    ),
    (
        Part::Core12,
        &[
            (CheckKind::Conforms, Grade::Passed, 6),
            (CheckKind::Violates, Grade::Passed, 87),
            (CheckKind::Violates, Grade::Unsupported, 4),
        ],
        "",
    ),
    (
        Part::Sparql10,
        &[(CheckKind::Violates, Grade::Passed, 15)],
        KNOWN_OF_SPARQL,
    ),
    (
        Part::SparqlValidation12,
        &[(CheckKind::Violates, Grade::Passed, 16)],
        KNOWN_OF_SPARQL,
    ),
    (
        Part::InferenceRules12,
        &[(CheckKind::Derive, Grade::Passed, 29)],
        include_str!("shacl_conformance_support/known-failures-of-rules.toml"),
    ),
];
const KNOWN_OF_SPARQL: &str =
    include_str!("shacl_conformance_support/known-failures-of-sparql.toml");
/// Four rules call functions, and a target is a query, in the form of the note about SHACL 1.0.
const DASH: &[(Part, Expected, &str)] = &[
    (
        Part::Core10,
        &[
            (CheckKind::Conforms, Grade::Passed, 1),
            (CheckKind::Violates, Grade::Passed, 3),
        ],
        "",
    ),
    (
        Part::Core12,
        &[
            (CheckKind::Conforms, Grade::Passed, 1),
            (CheckKind::Violates, Grade::Passed, 3),
        ],
        "",
    ),
    (
        Part::AdvancedFeatures10,
        &[
            (CheckKind::Derive, Grade::Passed, 3),
            (CheckKind::Derive, Grade::Unsupported, 4),
            (CheckKind::Violates, Grade::Passed, 1),
            (CheckKind::Violates, Grade::Unsupported, 1),
        ],
        "",
    ),
];

#[tokio::main]
async fn main() -> ExitCode {
    let cases = ShaclSuite::shacl_cases().expect("the suite is in the crate");
    let dash = ShaclSuite::dash_shacl().expect("the suite is in the crate");
    let mut runner = Runner::new(Shacl);
    for (suite, parts) in [(&cases, CASES), (&dash, DASH)] {
        for (part, expected, known) in parts {
            let known = KnownFailures::from_toml(known).expect("the known failures can be read");
            let checks = suite.checks(*part).known_failures(known);
            runner = runner.select(checks.expected_results(expected.iter().copied()));
        }
    }
    runner.main().await
}
