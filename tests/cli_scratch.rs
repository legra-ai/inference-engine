//! Memory, scratch files and workers do not change what the command writes.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Output, Stdio},
};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

struct Fixture(tempfile::TempDir);
impl Fixture {
    fn new() -> Self {
        let fixture = Self(tempfile::tempdir().unwrap());
        std::fs::create_dir(fixture.scratch()).unwrap();
        fixture
    }
    fn scratch(&self) -> std::path::PathBuf {
        self.0.path().join("scratch")
    }
    fn command(&self, input: &str, args: &[&str]) -> Command {
        let path = self.0.path().join("input.nq");
        std::fs::write(&path, input).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_inference-engine"));
        command.arg("--no-metadata").args(args).arg(path);
        command
    }
    fn run(&self, input: &str, args: &[&str]) -> Output {
        self.command(input, args).output().unwrap()
    }
    fn rows(&self, input: &str, args: &[&str]) -> BTreeSet<String> {
        let output = self.run(input, args);
        let text = String::from_utf8(output.stdout).unwrap();
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{errors}");
        let rows: BTreeSet<_> = text.lines().map(str::to_owned).collect();
        assert_eq!(rows.len(), text.lines().count(), "a fact is written twice");
        rows
    }
    fn is_clean(&self) -> bool {
        is_empty(&self.scratch())
    }
}
fn is_empty(directory: &Path) -> bool {
    std::fs::read_dir(directory).unwrap().next().is_none()
}

/// Numbers that look random and are the same in every run.
struct Numbers(u64);
impl Numbers {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) as usize % limit
    }
}
/// A graph whose statements use the vocabulary in every position, so that data
/// changes the meaning of the schema, and of RDFS itself.
fn varied(seed: u64, statements: usize) -> String {
    let mut numbers = Numbers(seed);
    let schema = ["subClassOf", "subPropertyOf", "domain", "range"];
    let known = [
        format!("<{RDF}type>"),
        format!("<{RDF}Property>"),
        format!("<{RDF}_1>"),
        format!("<{RDF}_7>"),
        format!("<{RDFS}Resource>"),
        format!("<{RDFS}Class>"),
        format!("<{RDFS}Literal>"),
        format!("<{RDFS}Datatype>"),
        format!("<{RDFS}member>"),
        format!("<{RDFS}ContainerMembershipProperty>"),
        format!("<{XSD}integer>"),
        format!("<{XSD}byte>"),
        format!("<{XSD}string>"),
    ];
    let literals = [
        format!("\"5\"^^<{XSD}byte>"),
        format!("\"500\"^^<{XSD}byte>"),
        format!("\"05\"^^<{XSD}integer>"),
        "\"text\"".to_owned(),
        "\"text\"@en".to_owned(),
    ];
    let mut graph = String::new();
    for _ in 0..statements {
        let iri = |numbers: &mut Numbers| match numbers.below(5) {
            0 => known[numbers.below(known.len())].clone(),
            1 => format!("<{RDFS}{}>", schema[numbers.below(4)]),
            _ => format!("<urn:{}>", numbers.below(8)),
        };
        let subject = iri(&mut numbers);
        let predicate = match numbers.below(3) {
            0 => iri(&mut numbers),
            1 => format!("<{RDFS}{}>", schema[numbers.below(4)]),
            _ => format!("<{RDF}type>"),
        };
        let object = match numbers.below(6) {
            0 => literals[numbers.below(literals.len())].clone(),
            1 => format!("<<( {} <urn:q> {} )>>", iri(&mut numbers), literals[0]),
            _ => iri(&mut numbers),
        };
        let name = ["", "<urn:g> ", "<urn:h> "][numbers.below(3)];
        graph += &format!("{subject} {predicate} {object} {name}.\n");
    }
    graph
}

#[test]
fn memory_and_workers_do_not_change_the_result() {
    let fixture = Fixture::new();
    for seed in 0..12 {
        let input = varied(seed, 4 + 3 * seed as usize);
        for profile in ["rdfs", "rdfs-core"] {
            let profile = ["--rules", profile];
            let expected = fixture.rows(&input, &[&profile[..], &["--workers", "1"]].concat());
            let others: [&[&str]; 3] = [
                &["--workers", "5"],
                &["--max-memory", "1"],
                &["--max-memory", "1", "--workers", "7"],
            ];
            for others in others {
                let found = fixture.rows(&input, &[&profile[..], others].concat());
                assert_eq!(found, expected, "{others:?}: {input}");
            }
        }
    }
}

/// The command closes the empty graph once and starts every graph from that. With
/// `--include-axioms` it derives everything for each graph.
#[test]
fn a_graph_that_starts_from_the_axioms_has_the_complete_closure() {
    let fixture = Fixture::new();
    let is_named = |row: &String| !row.contains("_:rdfs");
    let axioms = fixture.rows("", &["--include-axioms"]);
    // Every container property has the axioms of the first one.
    let first = |row: &str| {
        let row = row.replace("<urn:g> .", ".").replace("<urn:h> .", ".");
        row.replace(&format!("<{RDF}_7>"), &format!("<{RDF}_1>"))
    };
    // Only the complete closure interprets datatypes that the graph does not name.
    let graph = |row: &str| ["<urn:g> .", "<urn:h> ."].map(|name| row.ends_with(name));
    let is_unnamed = |row: &str, input: &str| {
        let names = [
            XSD.to_owned(),
            format!("{RDF}JSON"),
            format!("{RDF}XMLLiteral"),
            format!("{RDF}PlainLiteral"),
        ];
        let mut lines = input.lines().filter(|line| graph(line) == graph(row));
        let mut iris = row.split(['<', '>']);
        iris.any(|iri| {
            let is_datatype = names.iter().any(|name| iri.starts_with(name));
            is_datatype && !lines.any(|line| line.contains(iri))
        })
    };
    for seed in 100..130 {
        let input = varied(seed, 2 + seed as usize % 20);
        let shown = fixture.rows(&input, &[]);
        let complete = fixture.rows(&input, &["--include-axioms"]);
        let complete: BTreeSet<_> = complete.into_iter().filter(is_named).collect();
        assert!(shown.is_subset(&complete), "{input}");
        for hidden in complete.difference(&shown) {
            // With several spellings of a value there is equality, whose predicate is named.
            let of_equality = hidden.starts_with("<http://www.w3.org/2002/07/owl#sameAs> ");
            let expected = axioms.contains(&first(hidden)) || is_unnamed(hidden, &input);
            let expected = expected || of_equality;
            assert!(expected, "{hidden} is missing: {input}");
        }
    }
}

fn many_items(count: usize) -> String {
    let mut input = String::new();
    for class in 1..60 {
        let parent = class / 3;
        input += &format!("<urn:c{class}> <{RDFS}subClassOf> <urn:c{parent}> .\n");
    }
    for item in 0..count {
        let class = item % 60;
        input += &format!("<urn:i{item}> <{RDF}type> <urn:c{class}> .\n");
        input += &format!("<urn:i{item}> <urn:p> \"{item}\" .\n");
    }
    input
}

#[test]
fn scratch_is_used_when_memory_is_short_and_is_as_small_as_its_rows() {
    let fixture = Fixture::new();
    let input = many_items(3000);
    let scratch = fixture.scratch();
    let place = ["--scratch-dir", scratch.to_str().unwrap()];
    let expected = fixture.rows(&input, &place);
    let output = fixture.run(&input, &place);
    let used = |output: &Output| String::from_utf8_lossy(&output.stderr).contains("scratch files");
    assert!(!used(&output));

    // 6,059 facts of about 60 bytes, and what follows from them.
    let limit = ["--max-memory", "1", "--max-scratch-bytes", "2000000"];
    let limited = [&place[..], &limit].concat();
    assert_eq!(fixture.rows(&input, &limited), expected);
    assert!(used(&fixture.run(&input, &limited)));
    assert!(fixture.is_clean());

    let limit = ["--max-memory", "1", "--max-scratch-bytes", "20000"];
    let output = fixture.run(&input, &[&place[..], &limit].concat());
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("scratch byte limit exceeded"));
    assert!(fixture.is_clean());
}

#[test]
fn an_unusable_scratch_directory_is_an_error_only_if_it_was_chosen() {
    let fixture = Fixture::new();
    let input = "<urn:a> <urn:p> <urn:b> .\n";
    let missing = fixture.scratch().join("missing");
    let missing = missing.to_str().unwrap();
    let output = fixture.run(input, &["--scratch-dir", missing]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());

    let mut command = fixture.command(input, &["--max-memory", "1"]);
    let output = command.env("TMPDIR", missing).env("TMP", missing).output();
    let output = output.unwrap();
    assert!(output.status.success(), "everything stays in memory");
    assert!(String::from_utf8_lossy(&output.stdout).contains("<urn:a> <urn:p> <urn:b>"));
}

#[test]
fn a_killed_run_leaves_no_files() {
    let fixture = Fixture::new();
    let scratch = fixture.scratch();
    let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--max-memory", "1", "--scratch-dir"])
        .arg(&scratch)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(many_items(3000).as_bytes()).unwrap();
    // A stored assertion comes out while the input is still open.
    let mut line = String::new();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    output.read_line(&mut line).unwrap();
    assert!(line.contains("<urn:"));
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(fixture.is_clean());
}
