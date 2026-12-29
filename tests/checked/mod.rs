//! Runs `check` on shapes and data, and reads the results.
use std::{
    collections::BTreeMap,
    path::Path,
    process::{Command, Output, Stdio},
};

pub const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix shnex: <http://www.w3.org/ns/shacl-node-expr#> .
@prefix sparql: <http://www.w3.org/ns/sparql#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
";
const SHACL: &str = "<http://www.w3.org/ns/shacl#";

pub fn run(shapes: &str, data: &str, args: &str) -> Output {
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in [("shapes.ttl", shapes), ("data.ttl", data)] {
        write(folder.path(), name, text);
    }
    Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(folder.path())
        .args(args.split_whitespace())
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
fn write(folder: &Path, name: &str, text: &str) {
    std::fs::write(folder.join(name), format!("{PREFIXES}{text}")).unwrap();
}
/// The results as `focus value`, sorted, from the N-Quads of a run.
pub fn results(output: &Output) -> Vec<String> {
    let errors = String::from_utf8_lossy(&output.stderr);
    let is_good = matches!(output.status.code(), Some(0 | 1));
    assert!(is_good && !errors.contains("was used"), "{errors}");
    let text = String::from_utf8_lossy(&output.stdout);
    // The focus node and the value of each result.
    let mut found: BTreeMap<&str, [String; 2]> = BTreeMap::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, ' ');
        let (subject, predicate) = (parts.next().unwrap(), parts.next().unwrap());
        let object = parts.next().unwrap().trim_end_matches(" .");
        let object = object.split(" <urn:").next().unwrap();
        let short = object.replace("http://e.org/", "");
        let place = match predicate.strip_prefix(SHACL) {
            Some("focusNode>") => 0,
            Some("value>") => 1,
            _ => continue,
        };
        found.entry(subject).or_default()[place] = short
            .split("^^")
            .next()
            .unwrap()
            .trim_matches(['<', '>', '"'])
            .to_owned();
    }
    let mut all: Vec<_> = found.into_values().map(|pair| pair.join(" ")).collect();
    all.sort();
    all
}
/// Both ways to give shapes have to find the same.
pub fn check(shapes: &str, data: &str) -> Vec<String> {
    let apart = results(&run(shapes, data, "check data.ttl --shapes shapes.ttl"));
    let together = results(&run(shapes, data, "check data.ttl shapes.ttl"));
    assert_eq!(apart, together, "{shapes}");
    apart
}
