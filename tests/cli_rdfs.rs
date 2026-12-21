//! The `rdfs` profile of the installed command: the complete closure per graph.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeSet,
    io::Write,
    process::{Command, Output, Stdio},
};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

fn run(input: &str, args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--profile", "rdfs"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    child.wait_with_output().unwrap()
}
fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}
fn rows(output: &Output) -> BTreeSet<String> {
    assert!(output.status.success(), "{}", text(&output.stderr));
    let lines: Vec<_> = text(&output.stdout).lines().map(str::to_owned).collect();
    let rows: BTreeSet<_> = lines.iter().cloned().collect();
    assert_eq!(rows.len(), lines.len(), "each fact is written once");
    rows
}

#[test]
fn an_empty_input_yields_the_axiomatic_closure() {
    let output = run("", &[]);
    let rows = rows(&output);
    assert!(rows.contains(&format!("<{RDF}type> <{RDF}type> <{RDF}Property> .")));
    assert!(rows.contains(&format!("<{RDF}_1> <{RDFS}subPropertyOf> <{RDFS}member> .")));
    assert!(rows.contains(&format!("_:rdfs0_3 <{RDF}type> <{RDFS}Proposition> .")));
    let stderr = text(&output.stderr);
    assert!(stderr.contains("profile=rdfs; asserted=0"));
    assert!(!stderr.contains("restricted"));
}

#[test]
fn each_graph_is_closed_separately_with_terms_inside_triple_terms() {
    let input = format!(
        "<urn:a> <urn:q> <<( <urn:x> <{RDF}_5> \"n\"@en--ltr )>> <urn:g> .\n\
         <urn:a> <{RDF}_7> <urn:b> <urn:h> .\n"
    );
    let output = run(&input, &["--emit", "inferred"]);
    let rows = rows(&output);
    let member = format!("<{RDFS}subPropertyOf> <{RDFS}member>");
    assert!(rows.contains(&format!("<{RDF}_5> {member} <urn:g> .")));
    assert!(!rows.contains(&format!("<{RDF}_5> {member} <urn:h> .")));
    assert!(rows.contains(&format!("<urn:x> <{RDF}type> <{RDFS}Resource> <urn:g> .")));
    assert!(rows.contains(&format!("<urn:a> <{RDFS}member> <urn:b> <urn:h> .")));
    // Both graphs have their own witnesses, and there is no default graph.
    let witness = format!("<{RDF}type> <{RDFS}Proposition>");
    let witnesses: BTreeSet<_> = rows
        .iter()
        .filter(|row| row.contains(&witness))
        .map(|row| row.split_once(' ').unwrap().0)
        .collect();
    assert_eq!(witnesses.len(), 2);
    assert!(
        rows.iter()
            .all(|row| row.ends_with("<urn:g> .") || row.ends_with("<urn:h> ."))
    );
    assert!(text(&output.stderr).contains("generalized tuples"));
}

#[test]
fn selected_datatypes_type_values_and_reach_rules() {
    let input =
        format!("<urn:x> <{RDF}type> <{XSD}byte> .\n<{XSD}integer> <{RDFS}subClassOf> <urn:C> .\n");
    let selected = ["--datatype", "xsd:byte", "--datatype"];
    let integer = format!("{XSD}integer");
    let output = run(&input, &[&selected[..], &[&integer]].concat());
    assert!(rows(&output).contains(&format!("<urn:x> <{RDF}type> <urn:C> .")));
    assert!(text(&output.stderr).contains("1 resources have few possible datatype values"));
    assert!(!rows(&run(&input, &[])).contains(&format!("<urn:x> <{RDF}type> <urn:C> .")));
}

#[test]
fn a_strict_run_fails_with_the_contradiction() {
    let range = format!("<urn:p> <{RDFS}range> <{XSD}byte> .\n");
    for (literal, expected) in [
        (
            format!("\"300\"^^<{XSD}integer>"),
            "does not contain its value",
        ),
        (format!("\"many\"^^<{XSD}integer>"), "ill-typed literal"),
        ("\"a\"^^<urn:unknown>".to_owned(), ""),
    ] {
        let input = format!("{range}<urn:a> <urn:p> {literal} .\n");
        let output = run(
            &input,
            &[
                "--datatype",
                "xsd:byte",
                "--datatype",
                "xsd:integer",
                "--strict",
                "--buffer-output",
            ],
        );
        let stderr = text(&output.stderr);
        if expected.is_empty() {
            assert!(output.status.success(), "{stderr}");
            continue;
        }
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert!(output.stdout.is_empty());
        assert!(
            stderr.contains(expected) && stderr.contains(&literal),
            "{stderr}"
        );
        assert!(stderr.contains("the default graph is inconsistent"));
    }
}

const DATATYPES: [&str; 6] = [
    "--datatype",
    "xsd:byte",
    "--datatype",
    "xsd:integer",
    "--datatype",
    "xsd:date",
];

#[test]
fn datatype_errors_are_reported_and_the_run_completes() {
    let input = format!(
        "<urn:p> <{RDFS}range> <{XSD}byte> .\n<urn:p> <{RDFS}domain> <urn:D> .\n\
         <urn:a> <urn:p> \"300\"^^<{XSD}integer> .\n\
         <urn:b> <urn:p> \"many\"^^<{XSD}integer> <urn:g> .\n\
         <urn:x> <{RDF}type> <{XSD}byte> .\n<urn:x> <{RDF}type> <{XSD}date> .\n\
         <{XSD}byte> <{RDF}type> <{XSD}integer> .\n\
         <{XSD}integer> <{RDFS}subClassOf> <{XSD}byte> .\n"
    );
    let output = run(&input, &DATATYPES);
    let rows = rows(&output);
    // Every input triple is still there, and so is what follows from the valid part.
    for line in input.lines() {
        assert!(rows.contains(line), "{line}");
    }
    assert!(rows.contains(&format!("<urn:a> <{RDF}type> <urn:D> .")));
    assert!(!rows.contains(&format!("<urn:x> <{RDF}type> <{RDF}langString> .")));
    let stderr = text(&output.stderr);
    for line in [
        "5 data quality findings",
        "\"300\"^^<http://www.w3.org/2001/XMLSchema#integer> is typed by",
        ", at <urn:a> <urn:p>\n",
        ", at <urn:b> <urn:p>, in graph <urn:g>\n",
        "<urn:x> is in datatypes without a common value",
        "  1 literals without a valid lexical form",
        "  1 datatypes used as a literal value",
    ] {
        assert!(stderr.contains(line), "{line}: {stderr}");
    }
    assert_eq!(stderr.matches("is typed by").count(), 1);
}

#[test]
fn neither_mode_limits_the_number_of_reported_errors() {
    let input: String = (0..250)
        .map(|n| format!("<urn:a> <urn:p{n}> \"x{n}\"^^<{XSD}integer> .\n"))
        .collect();
    let output = run(&input, &DATATYPES);
    assert!(output.status.success());
    assert_eq!(
        text(&output.stderr)
            .matches("ill-typed literal \"x")
            .count(),
        250
    );
    let output = run(&input, &[&DATATYPES[..], &["--strict"]].concat());
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stderr)
            .matches("ill-typed literal \"x")
            .count(),
        250
    );
}

#[test]
fn strict_needs_the_profile_that_checks() {
    let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--strict", "--profile", "rdfs-core"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("--strict requires --profile rdfs"));
}

#[test]
fn exhausted_limits_and_unknown_datatypes_fail() {
    for (args, code) in [
        (["--max-steps", "50"], 1),
        (["--max-inferred", "50"], 1),
        (["--datatype", "xsd:unknown"], 2),
    ] {
        let output = run("", &[&args[..], &["--buffer-output"]].concat());
        assert_eq!(output.status.code(), Some(code), "{args:?}");
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn scratch_grows_with_the_stored_rows_and_not_with_the_number_of_writes() {
    // 3,059 facts over a class tree. Copying an index page for
    // each stored row needs more than twice this limit.
    let mut input = String::new();
    for class in 1..60 {
        let parent = class / 3;
        input += &format!("<urn:c{class}> <{RDFS}subClassOf> <urn:c{parent}> .\n");
    }
    for item in 0..1500 {
        let class = item % 60;
        input += &format!("<urn:i{item}> <{RDF}type> <urn:c{class}> .\n");
        input += &format!("<urn:i{item}> <urn:p> \"{item}\" .\n");
    }
    let output = run(&input, &["--max-scratch-bytes", "16000000"]);
    assert!(rows(&output).len() > 7000);
}
