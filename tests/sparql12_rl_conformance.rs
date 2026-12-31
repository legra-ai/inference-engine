//! The W3C tests for SPARQL 1.2 RL. Each check is a test of its own.
//!
//! `sparql-conformance` has the cases, asks the questions and judges the answers. Here is how the
//! engine is asked, and what it answers.
mod sparql12_rl_conformance_support;
use sparql_conformance::{
    Part, SparqlSuite,
    conformance_core::{index::CheckKind, judge::Grade, runner::Runner},
};
use sparql12_rl_conformance_support::SparqlRl;
use std::process::ExitCode;

/// All checks pass. Any other result fails, also "not supported".
const RULES: &[(CheckKind, Grade, usize)] = &[
    (CheckKind::Read, Grade::Passed, 146),
    (CheckKind::Refuse, Grade::Passed, 66),
    (CheckKind::Derive, Grade::Passed, 75),
];
const WELL_FORMED: &[(CheckKind, Grade, usize)] = &[
    (CheckKind::Member, Grade::Passed, 40),
    (CheckKind::NotMember, Grade::Passed, 46),
];
const STRATIFIED: &[(CheckKind, Grade, usize)] = &[
    (CheckKind::Member, Grade::Passed, 11),
    (CheckKind::NotMember, Grade::Passed, 10),
];

#[tokio::main]
async fn main() -> ExitCode {
    let suite = SparqlSuite::w3c_sparql12_rl().expect("the suite is in the crate");
    let selections = [
        (Part::Rules12, RULES),
        (Part::RulesWellFormed12, WELL_FORMED),
        (Part::RulesStratified12, STRATIFIED),
    ];
    let selections = selections.map(|(part, expected)| {
        let checks = suite.checks(part);
        checks.expected_results(expected.iter().copied())
    });
    let runner = Runner::new(SparqlRl);
    selections
        .into_iter()
        .fold(runner, Runner::select)
        .main()
        .await
}
