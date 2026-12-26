//! `inference-engine check` finds what a normal run finds, and writes no facts.
#![cfg(feature = "cli")]
mod consistency_support;
mod naive;
mod owl_support;
mod same_as_support;
use consistency_support::{ISSUE, SHACL, contradictions};
use same_as_support::Statements;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

const RULES: [&[&str]; 4] = [
    &[],
    &["--rules", "rdfs"],
    &["--rules", "owl-equality"],
    &["--rules", "owl-consistency"],
];

fn run(directory: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(directory)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
fn checked(directory: &Path, args: &[&str]) -> Output {
    run(directory, &[&["check"], args].concat())
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}
fn text(output: &Output) -> &str {
    std::str::from_utf8(&output.stdout).unwrap()
}

/// The results of a report, each with what it says, and whether the data conforms. The
/// names of the results are those of the run and differ.
fn results(output: &Output) -> (BTreeSet<Vec<String>>, bool) {
    let mut results = BTreeMap::<&str, Vec<String>>::new();
    let mut conforms = None;
    for line in text(output).lines() {
        let (subject, rest) = line.split_once(' ').unwrap();
        let (statement, _graph) = rest.rsplit_once(" <urn:uuid:").unwrap_or((rest, ""));
        if statement.contains("shacl#conforms> ") {
            conforms = Some(statement.contains("\"true\""));
        } else if statement.contains("shacl#conformanceDisallows> ") {
            // It is about the report, and names severities that no result has to have.
        } else if statement.contains(SHACL) && !statement.contains("shacl#result> ")
            || statement.contains("terms/source> ")
        {
            let result = results.entry(subject).or_default();
            result.push(statement.to_owned());
        }
    }
    let results = results
        .into_iter()
        // The report has a type of SHACL too.
        .filter(|(_, result)| result.len() > 1)
        .map(|(_, mut result)| {
            result.sort_unstable();
            result
        });
    let all: Vec<_> = results.collect();
    let distinct: BTreeSet<_> = all.iter().cloned().collect();
    assert_eq!(all.len(), distinct.len(), "a problem is reported twice");
    (distinct, conforms.expect("the output has a report"))
}
fn assert_agrees(directory: &Path, options: &[&str]) -> BTreeSet<Vec<String>> {
    let (normal, check) = (run(directory, options), checked(directory, options));
    assert!(normal.status.success(), "{normal:?}");
    let expected = results(&normal);
    assert_eq!(results(&check), expected, "{options:?}");
    let violation = format!("{SHACL}Violation");
    let violations = expected.0.iter().flatten().any(|s| s.contains(&violation));
    assert_eq!(check.status.code(), Some(i32::from(violations)));
    expected.0
}

/// Invalid values, in the default graph and in a named one.
const VALUES: &str = r#"<urn:a> <urn:p> "abc"^^<http://www.w3.org/2001/XMLSchema#integer> .
<urn:b> <urn:q> "300"^^<http://www.w3.org/2001/XMLSchema#integer> <urn:g> .
<urn:q> <http://www.w3.org/2000/01/rdf-schema#range> <http://www.w3.org/2001/XMLSchema#byte> <urn:g> .
<urn:x> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://www.w3.org/2001/XMLSchema#byte> .
<urn:x> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> <http://www.w3.org/2001/XMLSchema#string> .
"#;

/// Lists of which no two members may have something in common.
fn lists() -> String {
    let mut graph = Statements::default();
    for (kind, member, list) in [
        ("owl:AllDisjointClasses", "urn:c", "urn:classes"),
        ("owl:AllDisjointProperties", "urn:p", "urn:properties"),
        ("owl:AllDifferent", "urn:x", "urn:names"),
    ] {
        graph.add(list, "rdf:type", kind);
        graph.add(list, "owl:members", &format!("{list}0"));
        for n in 0..3 {
            let rest = [format!("{list}{}", n + 1), "rdf:nil".to_owned()];
            graph.add(&format!("{list}{n}"), "rdf:first", &format!("{member}{n}"));
            graph.add(&format!("{list}{n}"), "rdf:rest", &rest[n / 2]);
        }
    }
    graph.text()
}

#[test]
fn a_check_finds_what_a_normal_run_finds() {
    let directory = tempfile::tempdir().unwrap();
    let write = |text: &str| std::fs::write(directory.path().join("d.nq"), text).unwrap();
    write(VALUES);
    for rules in RULES {
        assert_agrees(directory.path(), &[rules, &["d.nq"]].concat());
    }
    let mut kinds = BTreeSet::new();
    for seed in 0..12 {
        let mut graph = contradictions(seed).text();
        graph.push_str(VALUES);
        graph.push_str(&lists());
        write(&graph);
        for rules in RULES {
            for limits in [&[][..], &["--max-memory", "1", "--workers", "2"]] {
                let found = assert_agrees(directory.path(), &[rules, limits, &["d.nq"]].concat());
                kinds.extend(
                    found
                        .into_iter()
                        .flatten()
                        .filter(|statement| statement.contains(ISSUE)),
                );
            }
        }
    }
    assert!(kinds.len() >= 9, "{kinds:?}");
}

/// A set of equal terms with a contradiction, larger than one mebibyte can resolve.
#[test]
fn a_contradiction_among_many_equal_terms_is_found_with_any_memory() {
    const TERMS: usize = 100_000;
    let directory = tempfile::tempdir().unwrap();
    let mut graph = String::new();
    let same_as = "<http://www.w3.org/2002/07/owl#sameAs>";
    for term in 1..TERMS {
        writeln!(graph, "<urn:t{}> {same_as} <urn:t{term}> .", term - 1).unwrap();
    }
    let last = TERMS - 1;
    writeln!(
        graph,
        "<urn:t0> <http://www.w3.org/2002/07/owl#differentFrom> <urn:t{last}> ."
    )
    .unwrap();
    std::fs::write(directory.path().join("d.nq"), graph).unwrap();
    let kinds = ["1", "2000"].map(|memory| {
        let found = assert_agrees(directory.path(), &["--max-memory", memory, "d.nq"]);
        assert!(!found.is_empty());
        let statements = found.into_iter().flatten();
        statements
            .filter(|statement| statement.contains(ISSUE))
            .collect::<BTreeSet<_>>()
    });
    assert_ne!(kinds[0], kinds[1], "the memory decides which kind it is");
    let output = checked(directory.path(), &["d.nq"]);
    assert!(text(&output).lines().count() < 100);
}

#[test]
fn the_output_has_no_facts_and_does_not_claim_any() {
    let directory = tempfile::tempdir().unwrap();
    let input = format!(
        "{VALUES}<urn:s> <http://www.w3.org/2002/07/owl#sameAs> <urn:t> .\n\
         <urn:s> <urn:good> <urn:o> .\n"
    );
    std::fs::write(directory.path().join("d.nq"), input).unwrap();
    let normal = run(directory.path(), &["d.nq"]);
    // The metadata of an earlier run is a part of the input too.
    std::fs::write(directory.path().join("again.nq"), &normal.stdout).unwrap();
    for input in ["d.nq", "again.nq"] {
        let output = checked(directory.path(), &[input]);
        let output = text(&output);
        assert!(!output.contains("urn:good"), "{output}");
        assert!(!output.contains("/output"), "{output}");
        assert!(!output.contains("same-as:"), "{output}");
        let mut graphs = BTreeSet::new();
        for line in output.lines() {
            graphs.insert(line.rsplit(' ').nth(1).unwrap());
        }
        assert_eq!(graphs.len(), 1, "only the graph of the run: {graphs:?}");
    }
    let to_file = ["--metadata-output", "report.ttl", "d.nq"];
    let output = checked(directory.path(), &to_file);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let report = std::fs::read_to_string(directory.path().join("report.ttl")).unwrap();
    assert!(report.contains("ValidationReport"));
}

#[test]
fn the_status_tells_bad_data_from_a_check_that_did_not_run() {
    let directory = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(directory.path().join(name), text).unwrap();
    write("good.nt", "<urn:a> <urn:p> <urn:b> .\n");
    write("bad.nq", VALUES);
    write("broken.nt", "<urn:a <urn:p> .\n");
    let digits = "1".repeat(2 << 20);
    let integer = "<http://www.w3.org/2001/XMLSchema#integer>";
    write(
        "large.nt",
        &format!("<urn:a> <urn:p> \"{digits}\"^^{integer} .\n"),
    );
    let status = |args: &[&str]| {
        let output = checked(directory.path(), args);
        (output.status.code().unwrap(), errors(&output).to_owned())
    };
    let (code, message) = status(&["good.nt"]);
    assert_eq!(code, 0);
    assert!(message.contains("no data quality findings"), "{message}");
    assert_eq!(status(&["bad.nq"]).0, 1);
    let (code, message) = status(&["large.nt"]);
    assert_eq!(code, 0, "a warning is no violation");
    assert!(message.contains("Literal not checked"), "{message}");
    let failures: [&[&str]; 5] = [
        &["broken.nt"],
        &["missing.nt"],
        &["--max-input-bytes", "3", "good.nt"],
        &["--output", "missing/report.nq", "good.nt"],
        &["--unknown", "good.nt"],
    ];
    for args in failures {
        assert_eq!(status(args).0, 2, "{args:?}");
    }
    // Nothing changes for a normal run.
    let normal = |args: &[&str]| run(directory.path(), args).status.code().unwrap();
    assert_eq!(normal(&["bad.nq"]), 0);
    assert_eq!(normal(&["--strict", "bad.nq"]), 1);
    assert_eq!(normal(&["broken.nt"]), 1);
}

#[test]
fn options_without_a_meaning_are_refused() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("d.nq"), VALUES).unwrap();
    let refused: [&[&str]; 7] = [
        &["--emit", "all"],
        &["--same-as", "linked"],
        &["--include-axioms"],
        &["--no-quality"],
        &["--no-metadata"],
        &["--strict"],
        &["--rules", "rdfs-core"],
    ];
    for args in refused {
        let output = checked(directory.path(), &[args, &["d.nq"]].concat());
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        assert!(errors(&output).contains(args[0]), "{}", errors(&output));
    }
    let help = checked(directory.path(), &["--help"]);
    assert!(help.status.success());
    let help = text(&help);
    assert!(help.contains("Usage: inference-engine check"), "{help}");
    for option in ["--emit", "--same-as", "--strict", "--no-metadata"] {
        assert!(!help.contains(&format!("      {option}")), "{option}");
    }
    assert!(help.contains("--metadata-output"));
}

#[test]
fn a_file_with_the_name_of_the_command_needs_its_folder() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("check"),
        "<urn:a> <urn:p> <urn:b> .\n",
    )
    .unwrap();
    for args in [&["./check"][..], &["--quiet", "check"]] {
        let output = run(
            directory.path(),
            &[&["--input-format", "nt"], args].concat(),
        );
        assert!(output.status.success(), "{output:?}");
        assert!(text(&output).contains("<urn:a> <urn:p> <urn:b>"));
    }
}

#[test]
fn a_small_default_stack_is_enough() {
    let directory = tempfile::tempdir().unwrap();
    let data = [&contradictions(0).text(), VALUES, &lists()].concat();
    std::fs::write(directory.path().join("d.nq"), data).unwrap();
    for command in [&["check"][..], &[]] {
        let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .current_dir(directory.path())
            // The stack of a thread that does not ask for a size.
            .env("RUST_MIN_STACK", (1024 * 1024).to_string())
            .args(command)
            .args(["--workers", "1", "d.nq"])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(matches!(output.status.code(), Some(0 | 1)), "{output:?}");
    }
}
