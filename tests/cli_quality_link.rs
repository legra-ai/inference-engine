//! The data that a validation report is about links to the report's graph with
//! `dqv:hasQualityMetadata`, and an input can have an IRI of the user's own.
#![cfg(feature = "cli")]
use oxrdf::{Dataset, GraphNameRef, NamedNode, NamedNodeRef, NamedOrBlankNodeRef, TermRef};
use oxrdfio::{RdfFormat, RdfParser};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const HAS_QUALITY: &str = "http://www.w3.org/ns/dqv#hasQualityMetadata";
const QUALITY_METADATA: &str = "http://www.w3.org/ns/dqv#QualityMetadata";
const DATASET: &str = "http://www.w3.org/ns/dcat#Dataset";
const DISTRIBUTION: &str = "http://www.w3.org/ns/dcat#Distribution";
const HAS_DISTRIBUTION: &str = "http://www.w3.org/ns/dcat#distribution";
const GENERATED: &str = "http://www.w3.org/ns/prov#wasGeneratedBy";
const USED: &str = "http://www.w3.org/ns/prov#used";
const REPORT: &str = "http://www.w3.org/ns/shacl#ValidationReport";
const ILL_TYPED: &str =
    "<http://e/a> <http://e/p> \"x\"^^<http://www.w3.org/2001/XMLSchema#integer> .\n";
const PLAIN: &str = "<http://e/b> <http://e/p> <http://e/c> .\n";

fn command(directory: &Path, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(directory)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

/// A folder with `a.nt`, ill-typed, and `b.nt`.
fn folder() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("a.nt"), ILL_TYPED).unwrap();
    fs::write(directory.path().join("b.nt"), PLAIN).unwrap();
    directory
}

struct Quads(Dataset);
impl Quads {
    fn of(bytes: &[u8], format: RdfFormat) -> Self {
        Self(
            RdfParser::from_format(format)
                .for_slice(bytes)
                .collect::<Result<_, _>>()
                .unwrap(),
        )
    }
    fn run(directory: &Path, args: &[&str]) -> Self {
        let output = command(directory, args, "");
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.code().is_some_and(|code| code < 2),
            "{args:?}: {errors}"
        );
        Self::of(&output.stdout, RdfFormat::NQuads)
    }
    fn subjects(&self, predicate: &str, object: &str) -> Vec<String> {
        let (predicate, object) = (
            NamedNodeRef::new(predicate).unwrap(),
            NamedNodeRef::new(object).unwrap(),
        );
        let mut subjects: Vec<_> = self
            .0
            .iter()
            .filter(|q| q.predicate == predicate && q.object == TermRef::from(object))
            .map(|q| q.subject.to_string())
            .collect();
        subjects.sort();
        subjects.dedup();
        subjects
    }
    fn objects(&self, subject: &str, predicate: &str) -> Vec<String> {
        let (subject, predicate) = (
            NamedNodeRef::new(subject).unwrap(),
            NamedNodeRef::new(predicate).unwrap(),
        );
        self.0
            .iter()
            .filter(|q| q.subject == NamedOrBlankNodeRef::from(subject) && q.predicate == predicate)
            .map(|q| q.object.to_string())
            .collect()
    }
    /// The graph of the run, which the report is in.
    fn graph(&self) -> String {
        let report = self.subjects(RDF_TYPE, REPORT);
        assert_eq!(report.len(), 1);
        let report = NamedNode::new(report[0].trim_matches(['<', '>'])).unwrap();
        let quad = self
            .0
            .iter()
            .find(|q| q.subject == NamedOrBlankNodeRef::from(&report))
            .unwrap();
        match quad.graph_name {
            GraphNameRef::NamedNode(graph) => graph.as_str().to_owned(),
            other => panic!("report outside a named graph: {other}"),
        }
    }
    /// The subjects linked to the graph, which must be typed as quality metadata.
    fn linked(&self) -> Vec<String> {
        let graph = self.graph();
        assert_eq!(
            self.subjects(RDF_TYPE, QUALITY_METADATA),
            [format!("<{graph}>")]
        );
        self.subjects(HAS_QUALITY, &graph)
    }
    fn output(&self) -> String {
        let dataset = self.subjects(RDF_TYPE, DATASET);
        let generated =
            |d: &&String| self.objects(d.trim_matches(['<', '>']), GENERATED).len() == 1;
        dataset.iter().find(generated).unwrap().clone()
    }
}

#[test]
fn one_input_and_the_facts_link_to_the_report() {
    let directory = folder();
    let quads = Quads::run(directory.path(), &["a.nt"]);
    let input = quads.subjects(RDF_TYPE, DISTRIBUTION);
    assert_eq!(input.len(), 1);
    let mut expected = vec![input[0].clone(), quads.output()];
    expected.sort();
    assert_eq!(quads.linked(), expected);
}

#[test]
fn more_inputs_link_through_a_dataset_of_them_all_in_check_too() {
    let directory = folder();
    for check in [false, true] {
        let args = if check {
            vec!["check", "a.nt", "b.nt"]
        } else {
            vec!["a.nt", "b.nt"]
        };
        let quads = Quads::run(directory.path(), &args);
        let linked = quads.linked();
        let combined: Vec<_> = linked
            .iter()
            .filter(|subject| {
                quads
                    .objects(subject.trim_matches(['<', '>']), HAS_DISTRIBUTION)
                    .len()
                    == 2
            })
            .collect();
        assert_eq!(combined.len(), 1, "{check}: {linked:?}");
        let mut parts = quads.objects(combined[0].trim_matches(['<', '>']), HAS_DISTRIBUTION);
        parts.sort();
        assert_eq!(parts, quads.subjects(RDF_TYPE, DISTRIBUTION));
        assert_eq!(
            linked.len(),
            if check { 1 } else { 2 },
            "{check}: {linked:?}"
        );
    }
}

#[test]
fn the_link_follows_the_report_and_not_the_other_kinds() {
    let directory = folder();
    let none = Quads::run(directory.path(), &["--no-quality", "a.nt"]);
    assert!(none.subjects(RDF_TYPE, QUALITY_METADATA).is_empty());
    assert!(none.0.iter().all(|q| q.predicate.as_str() != HAS_QUALITY));
    for args in [
        &["--no-distribution", "a.nt"][..],
        &["--no-provenance", "a.nt"],
    ] {
        let quads = Quads::run(directory.path(), args);
        assert_eq!(quads.linked().len(), 2, "{args:?}");
        assert_eq!(quads.subjects(RDF_TYPE, DATASET).len(), 1, "{args:?}");
    }
    let file = directory.path().join("m.trig");
    let file = file.to_str().unwrap();
    let output = command(directory.path(), &["--metadata-output", file, "a.nt"], "");
    assert!(output.status.success());
    let metadata = Quads::of(&fs::read(file).unwrap(), RdfFormat::TriG);
    assert_eq!(metadata.linked().len(), 2);
}

#[test]
fn an_input_can_have_an_iri_of_the_users_own() {
    let directory = folder();
    let own = "https://data.example/a?v=1";
    let path = directory.path().join("a.nt");
    let absolute = format!("{}={own}", path.to_str().unwrap());
    for named in [
        "a.nt=https://data.example/a?v=1",
        "./a.nt=https://data.example/a?v=1",
        &absolute,
    ] {
        let quads = Quads::run(directory.path(), &["--distribution", named, "a.nt", "b.nt"]);
        let inputs = quads.subjects(RDF_TYPE, DISTRIBUTION);
        assert!(inputs.contains(&format!("<{own}>")), "{named}: {inputs:?}");
        assert_eq!(inputs.len(), 2);
        assert_eq!(quads.subjects(USED, own).len(), 1);
        let text = quads.0.to_string();
        assert!(
            !text.contains(directory.path().to_str().unwrap()),
            "{named}"
        );
    }
    let output = command(
        directory.path(),
        &["--distribution", "-=urn:example:stdin"],
        PLAIN,
    );
    assert!(output.status.success());
    let quads = Quads::of(&output.stdout, RdfFormat::NQuads);
    assert_eq!(
        quads.subjects(RDF_TYPE, DISTRIBUTION),
        ["<urn:example:stdin>"]
    );
}

#[test]
fn a_wrong_distribution_is_a_usage_error() {
    let directory = folder();
    for args in [
        &["--distribution", "c.nt=https://e/c", "a.nt"][..],
        &["--distribution", "a.nt=relative", "a.nt"],
        &["--distribution", "a.nt", "a.nt"],
        &["--distribution", "-=https://e/s", "a.nt"],
        &[
            "--distribution",
            "a.nt=https://e/1",
            "--distribution",
            "./a.nt=https://e/2",
            "a.nt",
        ],
    ] {
        let output = command(directory.path(), args, "");
        assert!(!output.status.success(), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("--distribution"),
            "{args:?}"
        );
    }
}
