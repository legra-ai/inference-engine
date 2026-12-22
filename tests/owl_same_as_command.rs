//! What the command does with equal terms beside listing them.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeSet,
    fmt::Write as _,
    process::{Command, Output},
};

const SAME_AS: &str = "<http://www.w3.org/2002/07/owl#sameAs>";
const DIFFERENT: &str = "<http://www.w3.org/2002/07/owl#differentFrom>";
const TYPE: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#type>";
const FUNCTIONAL: &str = "<http://www.w3.org/2002/07/owl#FunctionalProperty>";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

fn run(input: &str, options: &[&str]) -> Output {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("input.nq");
    std::fs::write(&path, input).unwrap();
    Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--no-metadata", "--output-format", "nq"])
        .args(options)
        .arg(&path)
        .output()
        .unwrap()
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}
fn lines(output: &Output) -> BTreeSet<&str> {
    let text = std::str::from_utf8(&output.stdout).unwrap();
    text.lines().collect()
}
const ALL: [&str; 2] = ["--rules", "rdfs,owl-relational,owl-equality"];
const RULES: [&[&str]; 2] = [
    &["--rules", "owl-equality", "--same-as", "expanded"],
    &["--rules", "rdfs,owl-equality", "--same-as", "expanded"],
];

#[test]
fn a_strict_run_ends_at_an_equality_that_cannot_be() {
    let different = format!(
        "<urn:a> {SAME_AS} <urn:b> .\n<urn:b> {SAME_AS} <urn:c> .\n<urn:c> {DIFFERENT} <urn:a> .\n"
    );
    let values = format!(
        "<urn:p> {TYPE} {FUNCTIONAL} .\n<urn:s> <urn:p> \"1\" .\n<urn:s> <urn:p> \"2\" .\n"
    );
    let itself = format!("<urn:a> {DIFFERENT} <urn:a> .\n");
    let cases = [
        (
            different,
            "are stated to be different",
            "1 equalities of terms",
        ),
        (values, "have different values", "1 equalities of literals"),
        (
            itself,
            "are stated to be different",
            "1 equalities of terms",
        ),
    ];
    for (input, strict, tolerant) in cases {
        for rules in RULES {
            let output = run(&input, &[rules, &["--strict"]].concat());
            assert!(!output.status.success());
            assert!(errors(&output).contains("inconsistent: "), "{output:?}");
            assert!(errors(&output).contains(strict), "{output:?}");
            let output = run(&input, rules);
            assert!(output.status.success());
            assert!(errors(&output).contains(tolerant), "{output:?}");
        }
    }
    let output = run("", &["--rules", "owl-relational", "--strict"]);
    assert!(errors(&output).contains("--strict requires --rules rdfs or owl-equality"));
}

#[test]
fn a_finding_names_the_statement_and_the_check() {
    let input = format!(
        "<urn:a> {SAME_AS} <urn:b> .\n<urn:a> {DIFFERENT} <urn:b> .\n\
         <urn:p> {TYPE} {FUNCTIONAL} .\n<urn:s> <urn:p> \"1\" .\n<urn:s> <urn:p> \"2\" .\n"
    );
    let directory = tempfile::tempdir().unwrap();
    let report = directory.path().join("report.nt");
    let path = directory.path().join("input.nt");
    std::fs::write(&path, input).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .args(["--rules", "owl-equality", "--quiet", "--metadata-output"])
        .args([&report, &path])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let report = std::fs::read_to_string(report).unwrap();
    for part in [
        "constraint:StatedDifferent>",
        "constraint:DifferentValues>",
        "<http://www.w3.org/ns/shacl#conforms> \"false\"",
        "<http://www.w3.org/ns/shacl#focusNode> <urn:a>",
        "<http://www.w3.org/ns/shacl#resultPath> <urn:p>",
        "<http://www.w3.org/ns/shacl#value> \"2\"",
    ] {
        assert!(report.contains(part), "{part} is not in {report}");
    }
}

#[test]
fn names_with_a_fixed_meaning_cannot_be_equal() {
    let pairs = [
        (format!("<{XSD}integer>"), format!("<{XSD}string>")),
        (TYPE.to_owned(), "\"type\"".to_owned()),
    ];
    for (first, second) in pairs {
        let input = format!(
            "{first} {SAME_AS} {second} .\n<urn:a> {SAME_AS} {first} .\n\
             <urn:b> <urn:p> {second} .\n"
        );
        for rules in RULES {
            let strict = run(&input, &[rules, &["--strict"]].concat());
            assert_eq!(strict.status.code(), Some(1));
            let error = "each have a fixed meaning in RDF";
            assert!(errors(&strict).contains(error), "{strict:?}");
            let output = run(&input, rules);
            assert!(output.status.success(), "{output:?}");
            let finding = "1 equalities of terms with a fixed meaning";
            assert!(errors(&output).contains(finding), "{output:?}");
            // The rest is reasoned over.
            assert!(lines(&output).is_superset(&input.lines().collect()));
            assert!(lines(&output).contains(&*format!("{first} {SAME_AS} <urn:a> .")));
            assert!(!lines(&output).contains(&*format!("<urn:b> <urn:p> {first} .")));
        }
    }
    // Any number of other names for one of them is no problem.
    let input = format!(
        "<urn:type> {SAME_AS} {TYPE} .\n<urn:eq> {SAME_AS} {SAME_AS} .\n\
         <urn:a> <urn:eq> <urn:b> .\n<urn:a> <urn:type> <urn:c> .\n"
    );
    let output = run(&input, RULES[0]);
    assert!(output.status.success(), "{output:?}");
    assert!(lines(&output).contains(&*format!("<urn:b> {TYPE} <urn:c> .")));
}

/// A run that ends at a limit has written the input, and some of what it inferred.
#[test]
fn a_limit_ends_the_run_with_an_error_after_the_input() {
    let mut input = String::new();
    for i in 1..200 {
        writeln!(input, "<urn:x0> {SAME_AS} <urn:x{i}> .").unwrap();
    }
    let options = [RULES[0], &["--max-memory", "1"]].concat();
    let all = run(&input, &options);
    let limited = run(
        &input,
        &[&options[..], &["--max-inferred", "20000"]].concat(),
    );
    assert_eq!(limited.status.code(), Some(1));
    assert!(errors(&limited).contains("inferred tuple limit exceeded"));
    assert!(lines(&limited).is_superset(&input.lines().collect()));
    assert!(lines(&limited).is_subset(&lines(&all)));
    assert!(lines(&limited).len() < lines(&all).len());
    let buffered = [
        &options[..],
        &["--max-inferred", "20000", "--buffer-output"],
    ]
    .concat();
    let buffered = run(&input, &buffered);
    assert!(!buffered.status.success() && buffered.stdout.is_empty());
}

#[test]
fn graphs_have_their_own_equalities_and_inferred_rows_can_come_alone() {
    let input = format!(
        "<urn:a> {SAME_AS} <urn:b> <urn:g> .\n<urn:a> <urn:p> <urn:o> <urn:g> .\n\
         <urn:a> <urn:p> <urn:o> .\n<urn:a> <urn:p> <urn:o> <urn:h> .\n"
    );
    for rules in RULES {
        let all = run(&input, rules);
        assert!(lines(&all).contains("<urn:b> <urn:p> <urn:o> <urn:g> ."));
        assert!(!lines(&all).contains("<urn:b> <urn:p> <urn:o> ."));
        assert!(!lines(&all).contains("<urn:b> <urn:p> <urn:o> <urn:h> ."));
        let inferred = run(&input, &[rules, &["--emit", "inferred"]].concat());
        let asserted: BTreeSet<_> = input.lines().collect();
        let expected: BTreeSet<_> = lines(&all).difference(&asserted).copied().collect();
        assert_eq!(lines(&inferred), expected);
    }
}

/// A resource that is equal to a literal has the datatypes of its value.
#[test]
fn a_literal_keeps_its_datatypes_whatever_it_is_equal_to() {
    let input = format!(
        "<urn:x> {SAME_AS} \"300\"^^<{XSD}integer> .\n<urn:x> {TYPE} <{XSD}byte> .\n\
         <urn:y> {SAME_AS} \"7\"^^<{XSD}integer> .\n<urn:y> {TYPE} <{XSD}byte> .\n\
         <{XSD}byte> <http://www.w3.org/2000/01/rdf-schema#subClassOf> <urn:c> .\n"
    );
    let output = run(&input, RULES[1]);
    assert!(output.status.success(), "{output:?}");
    assert!(errors(&output).contains("1 literals"), "{output:?}");
    assert!(lines(&output).contains(&*format!("<urn:y> {TYPE} <urn:c> .")));
    assert!(!lines(&output).contains(&*format!("<urn:x> {TYPE} <urn:c> .")));
    let strict = run(&input, &[RULES[1], &["--strict"]].concat());
    assert!(!strict.status.success());
}

/// More equal terms than a table holds take several passes, with the same result.
#[test]
fn the_result_does_not_depend_on_how_many_terms_fit_in_memory() {
    let mut input = String::new();
    for i in 0..70_000 {
        let (a, b) = ((i * 7919) % 70_000, i % 3);
        writeln!(input, "<urn:{b}:{a}> {SAME_AS} <urn:{}:{a}> .", b + 1).unwrap();
        writeln!(input, "<urn:{b}:{a}> <urn:p> <urn:{}:{a}> .", b + 2).unwrap();
    }
    let sorted = |options: &[&str]| {
        let output = run(&input, &[RULES[0], options].concat());
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        // bounded: the output of one test.
        let mut lines: Vec<_> = text.lines().map(str::to_owned).collect();
        lines.sort_unstable();
        lines
    };
    let whole = sorted(&["--max-memory", "2000", "--workers", "8"]);
    // Four facts of each pair, two with the other term in each place, and three terms.
    assert!(whole.len() > 5 * 70_000);
    assert!(whole == sorted(&["--max-memory", "1"]));
}

/// A class with a contradiction and more terms than fit is left as it is. The run
/// goes on with everything else.
#[test]
fn a_contradiction_among_too_many_terms_is_one_finding() {
    let mut input = format!(
        "<urn:x0> {DIFFERENT} <urn:x60000> .\n<urn:a> {SAME_AS} <urn:b> .\n\
         <urn:b> <urn:p> <urn:x1> .\n"
    );
    for i in 0..60_000 {
        writeln!(input, "<urn:x{i}> {SAME_AS} <urn:x{}> .", i + 1).unwrap();
    }
    for rules in [&ALL[..], RULES[0], RULES[1]] {
        let outputs = ["1", "7"].map(|workers| {
            let options = ["--max-memory", "1", "--workers", workers];
            let output = run(&input, &[rules, &options].concat());
            assert!(output.status.success(), "{}", errors(&output));
            let finding = "1 sets of equal terms with a contradiction";
            assert!(errors(&output).contains(finding), "{}", errors(&output));
            assert!(errors(&output).contains("1 data quality findings"));
            assert!(lines(&output).is_superset(&input.lines().collect()));
            assert!(lines(&output).contains("<urn:a> <urn:p> <urn:x1> ."));
            assert!(!lines(&output).contains("<urn:a> <urn:p> <urn:x2> ."));
            output.stdout
        });
        let sorted = outputs.map(|text| {
            let mut lines: Vec<_> = text.split(|byte| *byte == b'\n').map(Vec::from).collect();
            lines.sort_unstable();
            lines
        });
        assert!(sorted[0] == sorted[1]);
        let options = ["--strict", "--max-memory", "1"];
        let strict = run(&input, &[rules, &options].concat());
        assert_eq!(strict.status.code(), Some(1));
        assert!(errors(&strict).contains("raise --max-memory"));
    }
    // With room for the terms, only one of the equalities is left out.
    let output = run(&input, &ALL);
    assert!(errors(&output).contains("1 equalities of terms stated to be different"));
}
