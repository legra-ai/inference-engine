//! Some W3C test cases for SHACL through the command.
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

/// The class of a note.
const NOTE: &str = "<https://ekgf.org/ontology/data-quality#Note>";

fn run(folder: &Path, args: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(folder)
        .args(args.split(' '))
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
/// The parts of the results of a report and whether the data conforms, without the blank nodes and
/// what the command notes about the documents.
fn report(text: &str) -> Vec<String> {
    let notes = text.lines().filter(|line| line.contains(NOTE));
    let notes: BTreeSet<_> = notes.filter_map(|line| line.split(' ').next()).collect();
    let parts = text.lines().filter_map(|line| {
        let (node, rest) = line.split_once(" <http://www.w3.org/ns/shacl#")?;
        if notes.contains(node) {
            return None;
        }
        let (part, object) = rest.split_once("> ")?;
        let is_told = [
            "conforms",
            "focusNode",
            "value",
            "resultSeverity",
            "sourceShape",
            "sourceConstraintComponent",
        ]
        .contains(&part);
        // The command puts the report in a graph.
        let object = object.trim_end_matches(" .");
        let object = object
            .rsplit_once(" <urn:uuid:")
            .map_or(object, |cut| cut.0);
        (is_told && !object.starts_with("_:")).then(|| format!("{part} {object}"))
    });
    let mut parts: Vec<_> = parts.collect();
    parts.sort_unstable();
    parts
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
/// The path of the first two is a list and an inverse path at once. SHACL 1.0 does not say what that
/// means, so `shacl_conformance.rs` cannot tell. The engine takes the list, as these cases do.
#[tokio::test]
async fn the_command_writes_the_expected_report() {
    let older = ShaclSuite::w3c_shacl10().unwrap();
    let newer = ShaclSuite::w3c_shacl12().unwrap();
    for (suite, id) in [
        (&older, "core-path-path-strange-001"),
        (&older, "core-path-path-strange-002"),
        (&newer, "core-property-qualifiedValueShape-001"),
        (&newer, "sparql-component-validator-001"),
    ] {
        let case = ConformanceCase::of(suite.suite(), id);
        let folder = tempfile::tempdir().unwrap();
        let text = case.document("manifest").await;
        std::fs::write(folder.path().join("all.ttl"), text).unwrap();
        let expected = report(&case.document("report").await);
        assert!(expected.len() > 1, "{id}: {expected:?}");
        for files in ["all.ttl", "all.ttl --shapes all.ttl"] {
            let output = run(folder.path(), &format!("check {files} --rules none"));
            assert_eq!(output.status.code(), Some(1), "{id}: {output:?}");
            let found = std::str::from_utf8(&output.stdout).unwrap();
            assert_eq!(report(found), expected, "{id}, {files}");
        }
    }
}
/// A query that SHACL forbids, and a function that the engine does not have.
#[tokio::test]
async fn the_command_refuses_shapes_that_cannot_be_used() {
    let suite = ShaclSuite::w3c_shacl12().unwrap();
    for (case, why) in [
        ("sparql-pre-binding-unsupported-sparql-001", "MINUS"),
        ("sparql-functions-spacedConcat-example", "spacedConcat"),
    ] {
        let case = ConformanceCase::of(suite.suite(), case);
        let folder = tempfile::tempdir().unwrap();
        let text = case.document("manifest").await;
        std::fs::write(folder.path().join("all.ttl"), text).unwrap();
        let output = run(folder.path(), "check all.ttl --rules none");
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
        let errors = std::str::from_utf8(&output.stderr).unwrap();
        assert!(errors.contains(why), "{errors}");
    }
}
