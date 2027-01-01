//! Some W3C test cases for SPARQL 1.2 RL, and EKGF cases for Datalog, through the command.
//!
//! `sparql12_rl_conformance.rs` and `datalog_cases_conformance.rs` ask the library about each case.
#![cfg(feature = "cli")]
mod conformance_case;
use conformance_case::ConformanceCase;
use datalog_conformance::DatalogSuite;
use sparql_conformance::SparqlSuite;
use std::{
    collections::BTreeSet,
    path::Path,
    process::{Command, Output, Stdio},
};

fn run(folder: &Path) -> Output {
    run_with(folder, "data.ttl")
}
fn run_with(folder: &Path, more: &str) -> Output {
    let args = format!("--rules ./rules.srl --emit inferred --no-metadata -q {more}");
    Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(folder)
        .args(args.split(' '))
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
fn statements(text: &str) -> BTreeSet<&str> {
    text.lines().collect()
}

/// Facts in the rules, `NOT`, a rule that uses its own facts, and a count.
#[tokio::test]
async fn the_command_infers_the_expected_facts_and_no_others() {
    let suite = SparqlSuite::w3c_sparql12_rl().unwrap();
    for case in [
        "eval-eval-data-02",
        "eval-eval-neg-02a",
        "examples-example-3",
        "eval-eval-group-05",
    ] {
        let documents = ConformanceCase::of(suite.suite(), case);
        let folder = tempfile::tempdir().unwrap();
        for (name, document) in [("rules.srl", "rules"), ("data.ttl", "data")] {
            let text = documents.document(document).await;
            std::fs::write(folder.path().join(name), text).unwrap();
        }
        let output = run(folder.path());
        assert_eq!(output.status.code(), Some(0), "{case}: {output:?}");
        let found = std::str::from_utf8(&output.stdout).unwrap();
        let facts = documents.document("facts").await;
        assert_eq!(statements(found), statements(&facts), "{case}");
    }
}
/// A text that does not follow the grammar, and rules that have no order because of a `NOT`.
#[tokio::test]
async fn the_command_refuses_rules_that_cannot_be_used() {
    let suite = SparqlSuite::w3c_sparql12_rl().unwrap();
    for (case, document, reason) in [
        ("syntax-test_134", "text", "expected \"{\""),
        ("stratification-test_10", "rules", "complete"),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let text = ConformanceCase::of(suite.suite(), case)
            .document(document)
            .await;
        std::fs::write(folder.path().join("rules.srl"), text).unwrap();
        std::fs::write(folder.path().join("data.ttl"), "<urn:a> <urn:b> <urn:c> .").unwrap();
        let output = run(folder.path());
        assert_eq!(output.status.code(), Some(1), "{case}: {output:?}");
        assert!(output.stdout.is_empty(), "{case}");
        let errors = std::str::from_utf8(&output.stderr).unwrap();
        assert!(errors.contains(reason), "{case}: {errors}");
    }
}
/// Two rules that need each other, `NOT` in three layers, and a count of what another rule infers.
#[tokio::test]
async fn the_command_runs_rules_in_their_order() {
    let suite = DatalogSuite::datalog_cases().unwrap();
    for case in [
        "recursion-two-rules",
        "negation-three-layers",
        "aggregate-count",
    ] {
        let documents = ConformanceCase::of(suite.suite(), case);
        let folder = tempfile::tempdir().unwrap();
        for (name, document) in [("rules.srl", "rules-sparql-rl"), ("data.nq", "data")] {
            let text = documents.document(document).await;
            std::fs::write(folder.path().join(name), text).unwrap();
        }
        let output = run_with(folder.path(), "data.nq");
        assert_eq!(output.status.code(), Some(0), "{case}: {output:?}");
        let found = std::str::from_utf8(&output.stdout).unwrap();
        let facts = documents.document("facts").await;
        assert_eq!(statements(found), statements(&facts), "{case}");
    }
}
/// With `owl-equality`, a rule finds what is said of a term under its other names.
#[tokio::test]
async fn the_command_gives_the_rules_equal_terms() {
    let suite = DatalogSuite::datalog_cases().unwrap();
    let documents = ConformanceCase::of(suite.suite(), "equality-copies-facts");
    let folder = tempfile::tempdir().unwrap();
    let rules = documents.document("rules-sparql-rl").await;
    std::fs::write(folder.path().join("rules.srl"), rules).unwrap();
    std::fs::write(folder.path().join("data.nt"), "").unwrap();
    let facts = documents.document("facts").await;
    for (more, all) in [
        ("--rules owl-equality --same-as expanded data.nt", true),
        ("data.nt", false),
    ] {
        let output = run_with(folder.path(), more);
        assert_eq!(output.status.code(), Some(0), "{more}: {output:?}");
        let found = std::str::from_utf8(&output.stdout).unwrap();
        let has_all = statements(&facts).is_subset(&statements(found));
        assert_eq!(has_all, all, "{more}: {found}");
    }
}
/// A variable without a value, and three rules that wait for each other.
#[tokio::test]
async fn the_command_refuses_unsafe_rules_and_circles() {
    let suite = DatalogSuite::datalog_cases().unwrap();
    for (case, reason) in [
        ("unsafe-not", "the body gives it no value"),
        ("negation-long-circle", "complete"),
    ] {
        let documents = ConformanceCase::of(suite.suite(), case);
        let folder = tempfile::tempdir().unwrap();
        for (name, document) in [("rules.srl", "rules-sparql-rl"), ("data.nq", "data")] {
            let text = documents.document(document).await;
            std::fs::write(folder.path().join(name), text).unwrap();
        }
        let output = run_with(folder.path(), "data.nq");
        assert_eq!(output.status.code(), Some(1), "{case}: {output:?}");
        assert!(output.stdout.is_empty(), "{case}");
        let errors = std::str::from_utf8(&output.stderr).unwrap();
        assert!(errors.contains(reason), "{case}: {errors}");
    }
}
