//! Some W3C test cases for SHACL rules through the command.
//!
//! `shacl_conformance.rs` asks the library about each case.
#![cfg(feature = "cli")]
mod conformance_case;
use conformance_case::ConformanceCase;
use shacl_conformance::ShaclSuite;
use std::{
    collections::BTreeSet,
    path::Path,
    process::{Command, Output, Stdio},
};

fn run(folder: &Path, args: &str) -> Output {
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

/// The first case has its rules in the data. They can also be read again as shapes.
#[tokio::test]
async fn the_command_infers_the_expected_facts_and_no_others() {
    let suite = ShaclSuite::w3c_shacl12().unwrap();
    for (case, data, shapes, files) in [
        (
            "inference-rules-rule-order-visibility",
            "manifest",
            "manifest",
            &["data.ttl", "data.ttl --shapes shapes.ttl"][..],
        ),
        (
            "inference-rules-rdfs-rdfs-subclass-1",
            "data",
            "shapes",
            &["data.ttl --shapes shapes.ttl"],
        ),
    ] {
        let case = ConformanceCase::of(suite.suite(), case);
        let folder = tempfile::tempdir().unwrap();
        for (name, document) in [("data.ttl", data), ("shapes.ttl", shapes)] {
            std::fs::write(folder.path().join(name), case.document(document).await).unwrap();
        }
        let facts = case.document("facts").await;
        for files in files {
            let args = format!("{files} --rules none --emit inferred --no-metadata");
            let output = run(folder.path(), &args);
            assert_eq!(output.status.code(), Some(0), "{args}: {output:?}");
            let found = std::str::from_utf8(&output.stdout).unwrap();
            assert_eq!(statements(found), statements(&facts), "{args}");
        }
    }
}
/// A rule without a value for a parameter that its template needs.
#[tokio::test]
async fn the_command_refuses_rules_that_cannot_be_used() {
    let suite = ShaclSuite::w3c_shacl12().unwrap();
    let case = "inference-rules-SPARQLRuleTemplate-missing-param";
    let case = ConformanceCase::of(suite.suite(), case);
    let folder = tempfile::tempdir().unwrap();
    let text = case.document("manifest").await;
    std::fs::write(folder.path().join("all.ttl"), text).unwrap();
    let output = run(folder.path(), "all.ttl --shapes all.ttl --rules none");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
    let errors = std::str::from_utf8(&output.stderr).unwrap();
    assert!(errors.contains("requiredParam"), "{errors}");
}
