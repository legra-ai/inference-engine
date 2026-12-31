//! Some W3C test cases for SPARQL 1.2 RL through the command.
//!
//! `sparql12_rl_conformance.rs` asks the library about each case.
#![cfg(feature = "cli")]
mod conformance_case;
use conformance_case::ConformanceCase;
use sparql_conformance::SparqlSuite;
use std::{
    collections::BTreeSet,
    path::Path,
    process::{Command, Output, Stdio},
};

fn run(folder: &Path) -> Output {
    let args = "--rules ./rules.srl data.ttl --emit inferred --no-metadata -q";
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
