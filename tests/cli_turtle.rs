//! What the command does with Turtle documents that are deep, wrong or without labels.
#![cfg(feature = "cli")]
use std::{fs, process::Command};

const PREFIX: &str = "@prefix : <https://e.org/> .\n";

/// The exit status, stdout and stderr for one document.
fn run(document: &str, options: &[&str]) -> (Option<i32>, String, String) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("d.ttl");
    fs::write(&path, format!("{PREFIX}{document}")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--rules", "rdfs-subclass", "--no-metadata"])
        .args(["--output-format", "nt"])
        .args(options)
        .arg(path)
        .output()
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (
        output.status.code(),
        text(output.stdout),
        text(output.stderr),
    )
}
fn nested(open: &str, close: &str, levels: usize) -> String {
    let (open, close) = (open.repeat(levels), close.repeat(levels));
    format!(":a :b {open}:c{close} .\n")
}

/// Such a document once ended the process with a stack overflow.
#[test]
fn triple_terms_that_are_too_deep_are_an_error() {
    for levels in [65, 5_000, 50_000] {
        let (status, facts, error) = run(&nested("<<( :a :b ", " )>>", levels), &[]);
        assert_eq!(status, Some(1), "{error}");
        assert!(facts.is_empty());
        assert!(error.contains("line 2: triple terms"), "{error}");
    }
    for levels in [1, 64] {
        let (status, facts, error) = run(&nested("<<( :a :b ", " )>>", levels), &[]);
        assert_eq!(status, Some(0), "{error}");
        assert_eq!(facts.matches("<<(").count(), levels);
    }
    let (status, facts, _) = run(&nested("<<( :a :b ", " )>>", 128), &["--max-depth", "128"]);
    assert_eq!(status, Some(0));
    assert_eq!(facts.matches("<<(").count(), 128);
    let (status, _, error) = run(&nested("<<( :a :b ", " )>>", 3), &["--max-depth", "2"]);
    assert_eq!(status, Some(1));
    assert!(error.contains("2 levels"), "{error}");
}

#[test]
fn property_lists_and_collections_can_be_deep() {
    for (open, close) in [("[ :b ", " ]"), ("( ", " )")] {
        let (status, facts, error) = run(&nested(open, close, 5_000), &[]);
        assert_eq!(status, Some(0), "{error}");
        assert!(facts.lines().count() > 5_000);
        let (status, _, error) = run(&nested(open, close, 10_001), &[]);
        assert_eq!(status, Some(1));
        assert!(error.contains("deeper than 10000 levels"), "{error}");
    }
}

#[test]
fn errors_have_the_line() {
    for (document, expected) in [
        (":a :b :c .\n:a :b .\n", "line 3: expected an object"),
        (":a :b :c .\n\n:a x:b :c .\n", "line 4: prefix \"x\""),
    ] {
        let (status, _, error) = run(document, &[]);
        assert_eq!(status, Some(1));
        assert!(error.contains(expected), "{error}");
    }
    let (_, _, error) = run(":a :b :c .", &["--max-document-bytes", "20"]);
    let cause = "input/document byte limit exceeded";
    assert_eq!(error.matches(cause).count(), 1, "{error}");
}

/// Nodes without a label never have the name of one that the document labels, whatever
/// that label is.
#[test]
fn nodes_without_a_label_stay_apart() {
    let labelled = "_:implied0_0 :is :labelled . _:input0_0 :is :labelled . _:0 :is :labelled .\n";
    let (status, facts, _) = run(
        &format!("{labelled}[ :is :implied ] . [] :is :implied ."),
        &[],
    );
    assert_eq!(status, Some(0));
    let mut subjects: Vec<_> = facts
        .lines()
        .map(|line| line.split(' ').next().unwrap())
        .collect();
    assert_eq!(subjects.len(), 5);
    subjects.sort_unstable();
    subjects.dedup();
    assert_eq!(subjects.len(), 5, "{facts}");
}

/// The same document gives the same names in each run.
#[test]
fn names_of_nodes_do_not_change_between_runs() {
    let document = ":a :b [ :c ( 1 2 ) ] .";
    let sorted = |facts: String| {
        let mut lines: Vec<_> = facts.lines().map(str::to_owned).collect();
        lines.sort();
        lines
    };
    let first = sorted(run(document, &[]).1);
    assert_eq!(first, sorted(run(document, &[]).1));
}

#[test]
fn a_graph_without_statements_is_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("d.trig");
    fs::write(&path, "<urn:empty> {} <urn:g> { <urn:a> <urn:b> <urn:c> }").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--rules", "rdfs-subclass", "--no-metadata"])
        .arg(path)
        .output()
        .unwrap();
    let facts = String::from_utf8(output.stdout).unwrap();
    assert_eq!(facts, "<urn:a> <urn:b> <urn:c> <urn:g> .\n");
}

#[test]
fn a_byte_order_mark_is_skipped() {
    let directory = tempfile::tempdir().unwrap();
    let fact = "<http://e.org/a> <http://e.org/p> <http://e.org/b> .\n";
    for name in ["d.ttl", "d.trig"] {
        let path = directory.path().join(name);
        fs::write(&path, format!("\u{feff}{fact}")).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .args(["--rules", "none", "--no-metadata"])
            .arg(path)
            .output()
            .unwrap();
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{name}: {error}");
        assert_eq!(String::from_utf8(output.stdout).unwrap(), fact, "{name}");
    }
}
