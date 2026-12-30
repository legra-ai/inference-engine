//! The approved W3C test cases of OWL 2 that have profile RL and the RDF-Based Semantics. Each check is a test of its own.
//!
//! `owl2-conformance` has the cases, asks the questions and judges the answers. Here is how the
//! engine is asked, and what it answers. `owl2_command.rs` asks the command.
mod owl2_conformance_support;
use owl2_conformance::{
    W3c,
    conformance_core::{Arguments, known::KnownFailures, runner::Runner},
};
use owl2_conformance_support::{Owl2Rl, expected};
use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let suite = W3c::open().expect("the suite is in the crate");
    let known = include_str!("owl2_conformance_support/known-failures.toml");
    let known = KnownFailures::from_toml(known).expect("the known failures can be read");
    let checks = suite.rl_with_rdf_based_semantics().known_failures(known);
    let arguments = Arguments::from_args();
    let run = Runner::new(Owl2Rl).select(checks).run(&arguments);
    let outcome = run.await.expect("the checks can run");
    eprint!("{}", outcome.summary());
    let differences = expected::differences(outcome.results());
    for difference in &differences {
        eprintln!("error: {difference}");
    }
    if differences.is_empty() {
        outcome.exit_code()
    } else {
        ExitCode::FAILURE
    }
}
