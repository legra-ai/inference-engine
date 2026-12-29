//! Blank nodes keep the labels of their document, also those that look like a label that a
//! reader or the command makes.
#![cfg(feature = "cli")]
use std::{collections::BTreeSet, fs, process::Command};

const LABELS: [&str; 8] = [
    "_-7",
    "_-d_-7",
    "_-x31",
    "_-",
    "implied0_7",
    "input0_7",
    "0",
    "a.b",
];
const IS: &str = "<urn:is> <urn:labelled>";
const AGE: &str = "<urn:age> \"old\"^^<http://www.w3.org/2001/XMLSchema#integer>";

/// The facts and the messages for two files with the same text.
fn run(extension: &str, document: &str) -> (Vec<String>, String) {
    let directory = tempfile::tempdir().unwrap();
    let files = ["a", "b"].map(|name| format!("{name}.{extension}"));
    for file in &files {
        fs::write(directory.path().join(file), document).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(directory.path())
        .args(["--rules", "rdfs", "--no-metadata", "--output-format", "nq"])
        .args(files)
        .output()
        .unwrap();
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{errors}");
    let facts = String::from_utf8(output.stdout).unwrap();
    (facts.lines().map(str::to_owned).collect(), errors)
}

#[test]
fn labels_of_a_document_are_kept_and_files_stay_apart() {
    for (extension, graph) in [("nt", ""), ("nq", "_:_-7 "), ("ttl", ""), ("trig", "")] {
        let mut document = String::new();
        for label in LABELS {
            document.push_str(&format!("_:{label} {IS} {graph}.\n"));
        }
        document.push_str(&format!("_:_-7 {AGE} {graph}.\n"));
        let (facts, errors) = run(extension, &document);
        for input in 0..2 {
            let graph = graph.replace("_:", &format!("_:input{input}_"));
            for label in LABELS {
                let fact = format!("_:input{input}_{label} {IS} {graph}.");
                assert!(facts.contains(&fact), "{extension}: {fact}\n{facts:#?}");
            }
            let finding = format!("Invalid literal: _:input{input}__-7 {AGE}");
            assert!(errors.contains(&finding), "{extension}: {errors}");
        }
        let labelled = facts.iter().filter(|fact| fact.contains(IS)).count();
        assert_eq!(labelled, 2 * LABELS.len(), "{extension}");
    }
}

/// Only Turtle and `TriG` have nodes without a label.
#[test]
fn nodes_without_a_label_have_a_name_that_no_label_gets() {
    let labels = LABELS.map(|label| format!("_:{label} {IS} .\n")).concat();
    let document = format!("{labels}[ {IS} ] . [] {IS} . <urn:s> <urn:p> ( 1 ) .\n[] {AGE} .");
    for extension in ["ttl", "trig"] {
        let (facts, errors) = run(extension, &document);
        let subjects: BTreeSet<_> = facts
            .iter()
            .filter(|fact| fact.contains(IS))
            .map(|fact| fact.split(' ').next().unwrap())
            .collect();
        for input in 0..2 {
            let of = |start: &str| {
                let start = format!("_:{start}{input}_");
                subjects
                    .iter()
                    .filter(|node| node.starts_with(&start))
                    .count()
            };
            assert_eq!(
                [of("input"), of("implied")],
                [LABELS.len(), 2],
                "{facts:#?}"
            );
            let finding = format!("Invalid literal: _:implied{input}_");
            assert!(errors.contains(&finding), "{errors}");
        }
        assert_eq!(subjects.len(), 2 * (LABELS.len() + 2));
    }
}
