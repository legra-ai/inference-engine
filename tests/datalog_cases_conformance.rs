//! The EKGF cases for Datalog. Each check is a test of its own.
//!
//! They have their rules in up to three notations. The engine reads one of them, SPARQL 1.2 RL.
mod sparql12_rl_conformance_support;
use datalog_conformance::{
    DatalogSuite, Feature, Level, Notation,
    conformance_core::{index::CheckKind, judge::Grade, profile::ProfileToken, runner::Runner},
};
use sparql12_rl_conformance_support::SparqlRl;
use std::process::ExitCode;

type Expected = &'static [(CheckKind, Grade, usize)];

// Any other result fails, also a new "not supported". What is not supported here is not run: a
// rule set in a notation that the engine does not read, or a level that it does not tell.
/// What the rules infer, and which rules cannot be used. All checks pass.
const RULES: Expected = &[
    (CheckKind::Read, Grade::Passed, 1),
    (CheckKind::Refuse, Grade::Passed, 1),
    (CheckKind::Derive, Grade::Passed, 44),
    (CheckKind::DeriveFails, Grade::Passed, 8),
];
/// The library says whether rules have layers, and not whether they are recursive or use `NOT`.
/// So the three checks of these two levels in SPARQL RL are not run either.
const NONRECURSIVE: Expected = &[(CheckKind::NotMember, Grade::Unsupported, 3)];
const POSITIVE: Expected = &[
    (CheckKind::Member, Grade::Unsupported, 3),
    (CheckKind::NotMember, Grade::Unsupported, 3),
];
/// Each check in SPARQL RL passes. The others are in the other two notations.
const STRATIFIED: Expected = &[
    (CheckKind::Member, Grade::Passed, 2),
    (CheckKind::Member, Grade::Unsupported, 4),
    (CheckKind::NotMember, Grade::Passed, 2),
    (CheckKind::NotMember, Grade::Unsupported, 4),
];
const AGGREGATES: Expected = &[
    (CheckKind::NotMember, Grade::Passed, 2),
    (CheckKind::NotMember, Grade::Unsupported, 3),
];
/// With `owl:sameAs` as equality. Each check in SPARQL RL passes.
const EQUALITY: Expected = &[
    (CheckKind::Entails, Grade::Passed, 2),
    (CheckKind::Entails, Grade::Unsupported, 4),
    (CheckKind::NotEntails, Grade::PassedNothingFound, 1),
    (CheckKind::NotEntails, Grade::Unsupported, 2),
    (CheckKind::DeriveFails, Grade::Unsupported, 1),
];
/// The notation of RDFox, which the engine does not read.
const RDFOX: Expected = &[
    (CheckKind::Read, Grade::Unsupported, 1),
    (CheckKind::Refuse, Grade::Unsupported, 1),
    (CheckKind::Derive, Grade::Unsupported, 46),
    (CheckKind::DeriveFails, Grade::Unsupported, 8),
];
/// The classic notation, which the engine does not read.
const CLASSIC: Expected = &[
    (CheckKind::Read, Grade::Unsupported, 1),
    (CheckKind::Refuse, Grade::Unsupported, 1),
    (CheckKind::Derive, Grade::Unsupported, 25),
    (CheckKind::DeriveFails, Grade::Unsupported, 5),
];

#[tokio::main]
async fn main() -> ExitCode {
    let suite = DatalogSuite::datalog_cases().expect("the suite is in the crate");
    let all = |part: ProfileToken, expected: Expected| {
        let checks = suite.checks(part);
        checks.expected_results(expected.iter().copied())
    };
    // The other checks of a level are those of a notation too.
    let level = |level: Level, expected| {
        all(level.into(), expected).kinds([CheckKind::Member, CheckKind::NotMember])
    };
    let selections = [
        all(Notation::SparqlRl.into(), RULES),
        level(Level::Nonrecursive, NONRECURSIVE),
        level(Level::Positive, POSITIVE),
        level(Level::Stratified, STRATIFIED),
        level(Level::StratifiedAggregates, AGGREGATES),
        all(Feature::Equality.into(), EQUALITY),
        all(Notation::Rdfox.into(), RDFOX),
        all(Notation::Classic.into(), CLASSIC),
    ];
    let runner = Runner::new(SparqlRl);
    selections
        .into_iter()
        .fold(runner, Runner::select)
        .main()
        .await
}
