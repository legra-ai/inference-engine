//! A run says which statements of OWL the selected rules do not use (ADR 0020).
#![cfg(feature = "cli")]
use std::{
    fmt::Write as _,
    path::Path,
    process::{Command, Output, Stdio},
};

const OWL: &str = "http://www.w3.org/2002/07/owl#";
const TYPE: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#type>";
const NUMBER: &str = "http://www.w3.org/2001/XMLSchema#nonNegativeInteger";
const KIND: &str = "<https://ekgf.org/ontology/data-quality#StatementWithoutEffect>";
const SHACL: &str = "http://www.w3.org/ns/shacl#";

fn run(directory: &Path, args: &[&str]) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(directory)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(matches!(output.status.code(), Some(0 | 1)), "{output:?}");
    output
}
fn of(input: &str, args: &[&str]) -> Output {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("d.nq"), input).unwrap();
    run(directory.path(), &[args, &["d.nq"]].concat())
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}
/// What the report says of each such result: focus, value, message and graph.
fn results(output: &Output) -> Vec<[String; 4]> {
    let text = std::str::from_utf8(&output.stdout).unwrap();
    let statements = |subject: &str, predicate: &str| -> Option<String> {
        let start = format!("{subject} <{predicate}> ");
        let line = text.lines().find_map(|line| line.strip_prefix(&start))?;
        let end = line.rfind(" <urn:uuid:").unwrap_or(line.len() - 2);
        Some(line[..end].to_owned())
    };
    let mut found = Vec::new();
    for line in text.lines().filter(|line| line.contains(KIND)) {
        let result = line.split(' ').next().unwrap();
        let of = |name: &str| statements(result, &format!("{SHACL}{name}"));
        // It is a note about the check, and not a result of a shape.
        assert_eq!(of("resultSeverity"), None);
        let note = "<https://ekgf.org/ontology/data-quality#Note>";
        let types = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
        assert_eq!(statements(result, types).unwrap(), note);
        assert!(text.contains(&format!(
            "<https://ekgf.org/ontology/data-quality#note> {result} "
        )));
        found.push([
            of("focusNode").unwrap(),
            of("value").unwrap(),
            of("resultMessage").unwrap(),
            statements(result, "http://purl.org/dc/terms/source").unwrap_or_default(),
        ]);
    }
    found.sort_unstable();
    found
}
fn conforms(output: &Output) -> bool {
    let text = std::str::from_utf8(&output.stdout).unwrap();
    let mut lines = text.lines();
    let line = lines.find(|line| line.contains("shacl#conforms>"));
    line.unwrap().contains("\"true\"")
}
fn has_self(subject: &str, graph: &str) -> String {
    format!("<{subject}> <{OWL}hasSelf> \"true\" {graph}.\n")
}

#[test]
fn each_reason_has_a_result_in_the_default_graph_and_in_a_named_one() {
    for graph in ["", "<urn:g> "] {
        let mut input = has_self("urn:s", graph);
        // The same statement again counts once, another object counts too.
        input.push_str(&has_self("urn:s", graph));
        writeln!(input, "<urn:s> <{OWL}hasSelf> \"false\" {graph}.").unwrap();
        writeln!(input, "<urn:p> {TYPE} <{OWL}TransitiveProperty> {graph}.").unwrap();
        writeln!(input, "<urn:o> <{OWL}imports> <urn:other> {graph}.").unwrap();
        let output = of(&input, &["--rules", "rdfs"]);
        let found = results(&output);
        let source = graph.trim();
        let expected = [
            (
                "urn:o",
                "imports",
                "1 statement with owl:imports is not used, because imported documents are not loaded. What they state was not read, unless they are inputs too.",
            ),
            (
                "urn:p",
                "TransitiveProperty",
                "1 statement with owl:TransitiveProperty is not used by the selected rules. The rule set owl-relational reads this term.",
            ),
            (
                "urn:s",
                "hasSelf",
                "2 statements with owl:hasSelf are not used by the selected rules. No rule set reads this term.",
            ),
        ];
        let expected = expected.map(|(focus, term, message)| {
            [
                format!("<{focus}>"),
                format!("<{OWL}{term}>"),
                format!("\"{message}\""),
                source.to_owned(),
            ]
        });
        assert_eq!(found, expected);
        assert!(conforms(&output));
        assert!(
            errors(&output).ends_with(
                "4 OWL statements are not used by the selected rules\n  \
             2 with owl:hasSelf\n  \
             1 with owl:TransitiveProperty, which --rules owl-relational reads\n  \
             1 with owl:imports; imported documents are not loaded\n"
            ),
            "{}",
            errors(&output)
        );
    }
}

#[test]
fn a_maximum_is_reported_only_with_a_value_that_no_rule_reads() {
    let mut input = String::new();
    for value in [0, 1, 2, 5] {
        writeln!(
            input,
            "<urn:r{value}> <{OWL}maxCardinality> \"{value}\"^^<{NUMBER}> ."
        )
        .unwrap();
    }
    let found = results(&of(&input, &[]));
    let [[focus, value, message, _]] = &found[..] else {
        panic!("{found:?}");
    };
    assert_eq!(
        (focus.as_str(), value),
        ("<urn:r2>", &format!("<{OWL}maxCardinality>"))
    );
    assert!(message.contains("2 statements with owl:maxCardinality have a value other than"));
    // Without a rule that reads the term, no value is used.
    let found = results(&of(&input, &["--rules", "rdfs"]));
    assert!(found[0][2].contains("4 statements with owl:maxCardinality are not used"));
    assert!(
        found[0][2].contains("owl-equality or owl-consistency"),
        "{found:?}"
    );
}

/// The report and the rules decide by the same value, however it is written.
#[test]
fn a_maximum_is_reported_exactly_if_no_rule_uses_it() {
    const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
    let typed = |lexical: &str, datatype: &str| format!("\"{lexical}\"^^<{XSD}{datatype}>");
    let exact = Some("exact-number");
    for (maximum, policies, is_used) in [
        (
            typed("0", "integer"),
            &[None, Some("xsd-strict"), exact][..],
            true,
        ),
        (typed("-0", "integer"), &[None, exact], true),
        (typed("-0", "nonNegativeInteger"), &[None], true),
        (
            typed("+01", "int"),
            &[None, Some("xsd-strict"), exact],
            true,
        ),
        (typed("1", "positiveInteger"), &[None], true),
        (typed("1.0", "decimal"), &[None, exact], true),
        // A double is another number than an integer, unless the policy says that it is not.
        (typed("1", "double"), &[None, Some("xsd-strict")], false),
        (typed("0", "float"), &[None], false),
        (typed("1", "double"), &[exact], true),
        (typed("10E-1", "double"), &[exact], true),
        (typed("-0", "float"), &[exact], true),
        (typed("1.5", "double"), &[None, exact], false),
        (typed("NaN", "double"), &[None, exact], false),
        // No value of these datatypes, and no number.
        (typed("0", "positiveInteger"), &[None, exact], false),
        (typed("1.0", "nonNegativeInteger"), &[None, exact], false),
        (typed("1", "boolean"), &[None, exact], false),
        (typed("1", "string"), &[None, exact], false),
        ("\"1\"^^<urn:number>".to_owned(), &[None, exact], false),
        ("<urn:1>".to_owned(), &[None, exact], false),
    ] {
        let restriction = format!(
            "<urn:r> <{OWL}maxCardinality> {maximum} .\n\
             <urn:r> <{OWL}onProperty> <urn:p> .\n\
             <urn:x> {TYPE} <urn:r> .\n\
             <urn:x> <urn:p> <urn:y> .\n\
             <urn:x> <urn:p> <urn:z> .\n"
        );
        // Another literal with the same number changes nothing, wherever it is.
        let one = format!("<urn:k> <urn:n> {} .\n", typed("1", "integer"));
        for input in [
            restriction.clone(),
            format!("{one}{restriction}"),
            format!("{restriction}{one}"),
        ] {
            for policy in policies {
                let options = policy.map(|policy| ["--numeric-identity", policy]);
                let output = of(&input, options.as_ref().map_or(&[], |options| &options[..]));
                let text = std::str::from_utf8(&output.stdout).unwrap();
                // By the number 1 the two values are equal. By the number 0 `urn:x` is a finding.
                let was_used = text.contains("owl#sameAs> <urn:")
                    || text.contains(&format!("<{SHACL}focusNode> <urn:x>"));
                assert_eq!(was_used, is_used, "{policy:?}\n{input}");
                assert_eq!(results(&output).is_empty(), is_used, "{policy:?}\n{input}");
            }
        }
    }
}

#[test]
fn what_the_rules_use_or_has_no_logic_is_not_reported() {
    let mut input = String::new();
    for class in [
        "Class",
        "Ontology",
        "NamedIndividual",
        "TransitiveProperty",
        "Restriction",
    ] {
        writeln!(input, "<urn:{class}> {TYPE} <{OWL}{class}> .").unwrap();
    }
    for property in [
        "versionInfo",
        "sameAs",
        "inverseOf",
        "priorVersion",
        "disjointWith",
    ] {
        writeln!(input, "<urn:a> <{OWL}{property}> <urn:b> .").unwrap();
    }
    // A term of OWL as a value says nothing by itself.
    writeln!(input, "<urn:a> <urn:about> <{OWL}hasSelf> .").unwrap();
    let output = of(&input, &[]);
    assert_eq!(results(&output), Vec::<[String; 4]>::new());
    assert!(!errors(&output).contains("not used by the selected rules"));
}

#[test]
fn a_check_and_a_normal_run_say_the_same_and_the_status_does_not_change() {
    let input = has_self("urn:s", "") + &has_self("urn:t", "<urn:g> ");
    let normal = of(&input, &[]);
    assert_eq!(normal.status.code(), Some(0));
    for args in [&["check"][..], &["--strict"], &["check", "--quiet"]] {
        let output = of(&input, args);
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        assert!(conforms(&output), "{args:?}");
        assert_eq!(results(&output), results(&normal), "{args:?}");
        let quiet = args.contains(&"--quiet");
        assert_eq!(
            errors(&output).contains("with owl:hasSelf"),
            !quiet,
            "{args:?}"
        );
    }
    // A violation still decides both, and warnings about a lack of rules do not hide it.
    let wrong = input + "<urn:a> <urn:p> \"x\"^^<http://www.w3.org/2001/XMLSchema#integer> .\n";
    let output = of(&wrong, &["check"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(!conforms(&output));
    assert_eq!(results(&output), results(&normal));
}

#[test]
fn a_report_says_which_severities_make_it_fail() {
    // Those of SHACL need no statement.
    for (options, stated) in [
        (&["check"][..], &[][..]),
        (
            &["check", "--conformance-disallows", "violation,debug"],
            &["Violation", "Debug"],
        ),
    ] {
        let output = of(&has_self("urn:s", ""), options);
        let text = std::str::from_utf8(&output.stdout).unwrap();
        let disallows = format!("<{SHACL}conformanceDisallows>");
        assert_eq!(text.matches(&disallows).count(), stated.len());
        for severity in stated {
            assert!(text.contains(&format!("{disallows} <{SHACL}{severity}>")));
        }
    }
}

#[test]
fn a_run_without_checks_or_with_a_rule_file_that_reads_the_term_reports_nothing() {
    let input = has_self("urn:s", "");
    let output = of(&input, &["--rules", "rdfs-core"]);
    assert!(!errors(&output).contains("not used"));
    let directory = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(directory.path().join(name), text).unwrap();
    write("d.nq", &input);
    write(
        "r.srl",
        &format!("RULE {{ ?s <urn:self> ?o }} WHERE {{ ?s <{OWL}hasSelf> ?o }}\n"),
    );
    let output = run(directory.path(), &["--rules", "rdfs,r.srl", "d.nq"]);
    assert!(
        std::str::from_utf8(&output.stdout)
            .unwrap()
            .contains("<urn:self>")
    );
    assert_eq!(results(&output), Vec::<[String; 4]>::new());
}

#[test]
fn many_statements_give_one_result_with_little_memory() {
    const MANY: usize = 100_000;
    let mut input = String::new();
    for n in 0..MANY {
        input.push_str(&has_self(&format!("urn:s{n}"), ""));
    }
    let limits = ["--rules", "rdfs", "--max-memory", "1", "--workers", "2"];
    for args in [&[][..], &["check"]] {
        let found = results(&of(&input, &[args, &limits].concat()));
        assert_eq!(found.len(), 1);
        assert!(found[0][2].starts_with("\"100000 statements with owl:hasSelf"));
    }
}
