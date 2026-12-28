//! Runs that check data against SHACL shapes.
#![cfg(feature = "cli")]
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::{Command, Output, Stdio},
};
use tempfile::TempDir;

const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
";
const SHAPES: &str = ":S sh:targetSubjectsOf :owner ; sh:property :Owner, :Age .
:Owner sh:path :owner ; sh:class :Person ; sh:message \"Owners are people.\"@en .
:Age sh:path :age ; sh:minCount 1 ; sh:severity sh:Warning .
";
const DATA: &str = ":owner rdfs:range :Person . :house :owner :building . :building a :Building .
";
const RESULTS: [&str; 2] = [
    "<house> <owner> <building> Violation Class <Owner> \"Owners are people.\"@en",
    "<house> <age> - Warning MinCount <Age> \"There is no value.\"",
];

/// A folder with files that start with the prefixes.
fn folder(files: &[(&str, &str)]) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in files {
        std::fs::write(folder.path().join(name), format!("{PREFIXES}{text}")).unwrap();
    }
    folder
}
fn run(folder: &Path, args: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(folder)
        .args(args.split_whitespace())
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
fn status(output: &Output) -> i32 {
    output.status.code().unwrap()
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}
fn lines(output: &Output) -> impl Iterator<Item = &str> {
    std::str::from_utf8(&output.stdout).unwrap().lines()
}
/// The statements that are not metadata.
fn facts(output: &Output) -> BTreeSet<&str> {
    lines(output)
        .filter(|line| !line.ends_with("> .") || !line.contains(" <urn:uuid:"))
        .collect()
}
/// The results of a report, and whether the data conforms.
fn report(output: &Output) -> (BTreeSet<String>, bool) {
    let mut conforms = None;
    let mut results = BTreeMap::<&str, BTreeMap<&str, String>>::new();
    for line in lines(output) {
        let Some((statement, _)) = line.rsplit_once(" <urn:uuid:") else {
            continue;
        };
        let mut parts = statement.splitn(3, ' ');
        let [subject, property, object] = [(); 3].map(|()| parts.next().unwrap());
        let property = property.trim_end_matches('>');
        let name = property.rsplit(['#', '/']).next().unwrap();
        if name == "conforms" {
            conforms = Some(object.starts_with("\"true\""));
        }
        let object = object
            .replace("http://e.org/", "")
            .replace("^^<http://www.w3.org/2001/XMLSchema#integer>", "");
        results.entry(subject).or_default().insert(name, object);
    }
    let results = results.into_values().filter_map(|result| {
        let get = |name| result.get(name).map_or("-", |text: &String| text);
        result.get("focusNode")?;
        let end = |name| {
            let text = get(name).trim_end_matches('>');
            let text = text.rsplit('#').next().unwrap();
            text.trim_end_matches("ConstraintComponent").to_owned()
        };
        let mut line = [get("focusNode"), get("resultPath"), get("value")].join(" ");
        for part in [
            &end("resultSeverity"),
            &end("sourceConstraintComponent"),
            get("sourceShape"),
            get("resultMessage"),
        ] {
            line = format!("{line} {part}");
        }
        if let Some(graph) = result.get("source") {
            line = format!("{line} in {graph}");
        }
        Some(line)
    });
    (
        results.collect(),
        conforms.expect("the output has a report"),
    )
}
fn expected(results: &[&str]) -> BTreeSet<String> {
    results.iter().map(|result| (*result).to_owned()).collect()
}

#[test]
fn it_does_not_matter_where_the_shapes_are() {
    let graph = format!(":shapes {{ {SHAPES} }}");
    let together = format!("{DATA}{SHAPES}");
    let folder = folder(&[
        ("data.ttl", DATA),
        ("shapes.ttl", SHAPES),
        ("shapes.trig", &graph),
        ("together.ttl", &together),
    ]);
    for args in [
        "data.ttl shapes.ttl",
        "shapes.ttl data.ttl",
        "together.ttl",
        "data.ttl shapes.trig",
        "data.ttl --shapes shapes.ttl",
        "data.ttl --shapes shapes.trig",
        "data.ttl shapes.ttl --shapes shapes.ttl",
        "data.ttl shapes.ttl --workers 1 --max-memory 1",
        "data.ttl shapes.ttl --rules rdfs-core",
        "data.ttl shapes.ttl --same-as compact",
    ] {
        let normal = run(folder.path(), args);
        assert_eq!(report(&normal), (expected(&RESULTS), false), "{args}");
        assert_eq!(status(&normal), 0, "{args}");
        if !args.contains("compact") {
            let check = run(folder.path(), &format!("check {args}"));
            assert_eq!(report(&check), (expected(&RESULTS), false), "{args}");
            assert_eq!(status(&check), 1, "{args}");
            assert!(facts(&check).is_empty());
            let said = errors(&check);
            assert!(said.contains("3 shapes checked against the stated facts\n"));
            assert!(said.contains("2 data quality findings\n  1 violation of a shape\n"));
            let line = "- Violation of a shape: <http://e.org/house> <http://e.org/owner> \
                        <http://e.org/building>: Owners are people.\n";
            assert!(said.contains(line), "{said}");
        }
    }
}

#[test]
fn shapes_change_no_facts() {
    let folder = folder(&[("data.ttl", DATA), ("shapes.ttl", SHAPES)]);
    let plain = run(folder.path(), "data.ttl");
    let apart = run(folder.path(), "data.ttl --shapes shapes.ttl");
    assert_eq!(facts(&apart), facts(&plain));
    // The rule for ranges makes the building a person, and the shape does not see that.
    let person = "<http://e.org/building> <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> \
                  <http://e.org/Person>";
    assert!(facts(&apart).iter().any(|fact| fact.starts_with(person)));
    let among = run(folder.path(), "data.ttl shapes.ttl");
    assert!(facts(&among).is_superset(&facts(&plain)));
}

#[test]
fn only_a_violation_fails_a_check() {
    for (severity, conforms, code) in [
        ("sh:Violation", false, 1),
        ("sh:Warning", false, 0),
        ("sh:Info", false, 0),
        ("sh:Debug", true, 0),
        (":Severity", true, 0),
    ] {
        let shape =
            format!(":S sh:targetNode :a ; sh:nodeKind sh:Literal ; sh:severity {severity} .");
        let folder = folder(&[("all.ttl", &shape)]);
        for (args, code) in [("check all.ttl", code), ("all.ttl", 0)] {
            let output = run(folder.path(), args);
            let (results, conformance) = report(&output);
            assert_eq!((results.len(), conformance), (1, conforms), "{severity}");
            assert_eq!(status(&output), code, "{severity}");
            let told = errors(&output).contains("sh:conforms is false in the report");
            let is_check = args.starts_with("check");
            assert_eq!(told, is_check && !conforms && code == 0, "{severity}");
        }
    }
}

#[test]
fn shapes_that_cannot_be_used_end_a_check_and_not_a_normal_run() {
    let refused = [
        (
            ":S sh:targetNode :a ; sh:values :T .",
            "sh:values needs a sh:path that is a single property",
        ),
        (":S sh:targetNode :a ; sh:nodeKind 1 .", "sh:nodeKind"),
        (
            ":S sh:targetNode :a ; sh:pattern \"(a)\\\\1\" .",
            "sh:pattern",
        ),
        (
            ":S sh:targetNode :a ; sh:property :P . :P sh:path :p ; sh:property :P .",
            "leads back to the shape itself",
        ),
    ];
    for (shape, reason) in refused {
        let folder = folder(&[("data.ttl", DATA), ("bad.ttl", shape), ("good.ttl", SHAPES)]);
        std::fs::write(folder.path().join("out.nq"), "kept").unwrap();
        for args in [
            "data.ttl --shapes good.ttl --shapes bad.ttl -o out.nq",
            "check data.ttl --shapes bad.ttl -o out.nq",
            "check data.ttl good.ttl bad.ttl",
        ] {
            let output = run(folder.path(), args);
            assert_eq!(status(&output), 2, "{args}");
            assert!(errors(&output).contains(reason), "{}", errors(&output));
        }
        let kept = std::fs::read_to_string(folder.path().join("out.nq")).unwrap();
        assert_eq!(kept, "kept", "no output is opened");

        // The other shapes are not used either.
        let output = run(folder.path(), "data.ttl good.ttl bad.ttl");
        assert_eq!(status(&output), 0);
        let (results, conforms) = report(&output);
        assert!(!conforms);
        assert_eq!(results.len(), 1, "{results:?}");
        let result = results.first().unwrap();
        assert!(
            result.contains(" Warning https://ekgf.org")
                || result.contains(" Warning StatementWithoutEffect ")
        );
        assert!(result.contains("No shape of the input was used: "));
        assert!(errors(&output).contains("no shape of the input was used: "));
        let plain = run(folder.path(), "data.ttl good.ttl bad.ttl --shapes good.ttl");
        assert_eq!(facts(&output), facts(&plain));
    }
}

#[test]
fn data_cannot_switch_off_shapes_that_are_apart() {
    let data = format!("{DATA}:Owner sh:deactivated true . :Other sh:targetNode :b ; sh:in () .");
    let folder = folder(&[("data.ttl", &data), ("shapes.ttl", SHAPES)]);
    let output = run(folder.path(), "check data.ttl --shapes shapes.ttl");
    assert_eq!(report(&output), (expected(&RESULTS), false));
    let output = run(folder.path(), "check data.ttl shapes.ttl");
    let (results, _) = report(&output);
    assert!(!results.contains(RESULTS[0]) && results.contains(RESULTS[1]));
}

#[test]
fn rules_that_check_nothing_need_shapes() {
    let folder = folder(&[("data.ttl", DATA), ("shapes.ttl", SHAPES)]);
    for args in [
        "check data.ttl --rules rdfs-core",
        "check data.ttl --rules rdfs-core --shapes data.ttl",
    ] {
        let output = run(folder.path(), args);
        assert_eq!(status(&output), 2, "{args}");
        assert!(errors(&output).contains("check needs shapes, or --rules rdfs"));
    }
    // With other rules it is a check, and says that it had no shapes.
    let output = run(folder.path(), "check data.ttl --shapes data.ttl");
    assert_eq!(status(&output), 0);
    assert!(errors(&output).contains("the files of --shapes have no shapes\n"));
    let output = run(folder.path(), "check data.ttl");
    assert!(errors(&output).contains("no shapes among the inputs\n"));
    // A normal run without shapes says nothing of them, and has no report for such rules.
    let output = run(folder.path(), "data.ttl --rules rdfs-core");
    assert!(!errors(&output).contains("shapes"));
    assert!(lines(&output).all(|line| !line.contains("shacl#")));
}

#[test]
fn each_graph_is_checked_by_itself() {
    let data = ":g { :house :owner :x . } :h { :x a :Person . :flat :owner :y . :y a :Person }";
    let shape = ":S sh:targetSubjectsOf :owner ; sh:property :P .
        :P sh:path :owner ; sh:class :Person .";
    let folder = folder(&[("data.trig", data), ("shapes.ttl", shape)]);
    let output = run(folder.path(), "check data.trig shapes.ttl");
    let result = "<house> <owner> <x> Violation Class <P> \
                  \"The value is no instance of <Person>.\" in <g>";
    assert_eq!(report(&output).0, expected(&[result]));
}

#[test]
fn a_node_is_required_even_if_there_is_no_data() {
    let shape = ":S sh:targetNode :a ; sh:property :P . :P sh:path :p ; sh:minCount 1 .";
    let folder = folder(&[("empty.ttl", ""), ("shapes.ttl", shape)]);
    let output = run(folder.path(), "check empty.ttl --shapes shapes.ttl");
    let result = "<a> <p> - Violation MinCount <P> \"There is no value.\"";
    assert_eq!(report(&output).0, expected(&[result]));
    assert_eq!(status(&output), 1);
}

#[test]
fn the_report_of_an_earlier_run_is_no_data() {
    let shapes = format!("{SHAPES}:R sh:targetClass sh:ValidationReport ; sh:in () .");
    let folder = folder(&[("data.ttl", DATA), ("shapes.ttl", &shapes)]);
    // The first output has a report, whose graph is not checked.
    let first = run(
        folder.path(),
        "data.ttl shapes.ttl --emit asserted -o first.nq",
    );
    assert_eq!(status(&first), 0);
    let second = run(folder.path(), "check first.nq");
    assert_eq!(report(&second), (expected(&RESULTS), false));
}

#[test]
fn a_blank_node_of_the_shapes_files_is_none_of_the_data() {
    let shape = ":S sh:targetNode :a ; sh:property :P . :P sh:path :p ; sh:hasValue _:x .";
    let folder = folder(&[("data.ttl", ":a :p _:x ."), ("shapes.ttl", shape)]);
    let output = run(folder.path(), "check data.ttl --shapes shapes.ttl");
    assert_eq!(report(&output).0.len(), 1);
}

#[test]
fn links_to_other_shapes_are_reported() {
    let links = ":data sh:shapesGraph :elsewhere, :nowhere .";
    let shapes = format!("{SHAPES}:o owl:imports :more .");
    let folder = folder(&[("data.ttl", links), ("shapes.ttl", &shapes)]);
    for args in [
        "check data.ttl --shapes shapes.ttl",
        "check data.ttl shapes.ttl",
        "check data.ttl shapes.ttl --rules rdfs-core",
    ] {
        let output = run(folder.path(), args);
        let (results, conforms) = report(&output);
        assert!(conforms && status(&output) == 0, "{args}");
        let count = |text| {
            results
                .iter()
                .filter(|result| result.contains(text))
                .count()
        };
        assert_eq!(count("shapesGraph>"), 1, "{args}: {results:?}");
        assert_eq!(count("There are 2 such statements."), 1);
        assert_eq!(count("owl#imports>"), 1, "{args}: {results:?}");
        assert!(
            results
                .iter()
                .all(|result| result.contains(" - StatementWithoutEffect "))
        );
    }
}

#[test]
fn personal_data_is_not_shown_on_stderr() {
    let data = ":a :mail \"jane.doe@example.com\" .";
    let shape = ":S sh:targetSubjectsOf :mail ; sh:property :P .
        :P sh:path :mail ; sh:maxLength 3 .";
    let folder = folder(&[("data.ttl", data), ("shapes.ttl", shape)]);
    let output = run(folder.path(), "check data.ttl shapes.ttl");
    assert!(
        errors(&output).contains("(withheld: "),
        "{}",
        errors(&output)
    );
    assert!(!errors(&output).contains("jane.doe"));
    assert!(report(&output).0.first().unwrap().contains("jane.doe"));
}

#[test]
fn a_shapes_file_is_a_plan_and_no_input() {
    let folder = folder(&[("data.ttl", DATA), ("shapes.ttl", SHAPES)]);
    let output = run(folder.path(), "data.ttl --shapes shapes.ttl");
    let count = |text| lines(&output).filter(|line| line.contains(text)).count();
    assert_eq!(count("prov#used>"), 1);
    assert_eq!(count("raw#fileName> \"shapes.ttl\""), 1);
    let plans = lines(&output).filter(|line| line.contains("prov#hadPlan>"));
    assert_eq!(
        plans
            .filter(|line| !line.contains("urn:inference-engine:"))
            .count(),
        1
    );
}

#[test]
fn a_shapes_file_is_not_overwritten_or_read_from_stdin() {
    let folder = folder(&[("data.ttl", DATA), ("shapes.ttl", SHAPES)]);
    for (args, reason) in [
        (
            "data.ttl --shapes shapes.ttl -o shapes.ttl",
            "must not replace a shapes file",
        ),
        ("data.ttl --shapes -", "--shapes needs a file"),
        ("data.ttl --shapes missing.ttl", "reading missing.ttl"),
    ] {
        let output = run(folder.path(), args);
        assert!(!output.status.success(), "{args}");
        assert!(errors(&output).contains(reason), "{}", errors(&output));
    }
}

/// Whether two literals are one node for the shapes depends on the facts that they see, and not on
/// the output or on rules that have nothing to do with it.
#[test]
fn equal_values_are_one_node_whatever_the_output_is() {
    let folder = folder(&[
        ("data.ttl", ":a :p 5 . :b :p 05 . :c :p 6 ."),
        (
            "shapes.ttl",
            ":S sh:targetSubjectsOf :p ; sh:property :P .
             :P sh:path :p ; sh:hasValue 5 ; sh:message \"No five.\" .",
        ),
    ]);
    let rule = "RULE { ?x <urn:q> ?y } WHERE { ?x <urn:nothing> ?y }";
    std::fs::write(folder.path().join("other.srl"), rule).unwrap();
    let missing = |nodes: &[&str]| -> BTreeSet<String> {
        let result = |node| format!("<{node}> <p> - Violation HasValue <P> \"No five.\"");
        nodes.iter().map(result).collect()
    };
    for (rules, args) in [
        ("owl2-rl", "check"),
        ("owl2-rl", "--same-as compact"),
        ("owl2-rl", "--same-as expanded"),
        ("owl2-rl,other.srl", "check"),
        ("rdfs", "check"),
        ("rdfs,other.srl", "check"),
        ("rdfs", ""),
        ("none", "check"),
    ] {
        for shapes_on in ["stated", "inferred"] {
            let args = format!(
                "{args} data.ttl --shapes shapes.ttl --rules {rules} --shapes-on {shapes_on}"
            );
            let is_equal = rules.starts_with("owl2-rl") && shapes_on == "inferred";
            let expected = missing(if is_equal { &["c"] } else { &["b", "c"] });
            let output = run(folder.path(), &args);
            assert_eq!(report(&output).0, expected, "{args}: {}", errors(&output));
        }
    }
}
