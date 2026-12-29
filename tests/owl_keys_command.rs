//! The command makes terms equal by keys and by restrictions to one value.
#![cfg(feature = "cli")]
mod naive;
mod owl_support;
mod same_as_support;
use same_as_support::{OPTIONS, Statements, command};
use std::{fmt::Write, path::PathBuf, process::Output};

struct Input {
    directory: tempfile::TempDir,
}
impl Input {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        Self { directory }
    }
    fn run(&self, text: &str, options: &[&str]) -> Output {
        let path: PathBuf = self.directory.path().join("input.nt");
        std::fs::write(&path, text).unwrap();
        command(&path, options)
    }
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}
/// A key of `urn:c` with these properties.
fn key(graph: &mut Statements, properties: &[&str]) {
    graph.add("urn:c", "owl:hasKey", "urn:l0");
    for (i, property) in properties.iter().enumerate() {
        let cell = format!("urn:l{i}");
        let rest = match i + 1 {
            next if next == properties.len() => "rdf:nil".to_owned(),
            next => format!("urn:l{next}"),
        };
        graph.add(&cell, "rdf:first", property);
        graph.add(&cell, "rdf:rest", &rest);
    }
}

/// All pairs of these members would be 36 million, and as many of the values.
#[test]
fn many_equal_terms_take_no_pairs() {
    const MEMBERS: usize = 6_000;
    let input = Input::new();
    let mut graph = Statements::default();
    key(&mut graph, &["urn:first", "urn:last"]);
    graph.add("urn:one", "owl:onProperty", "urn:p");
    let one = "\"1\"^^<http://www.w3.org/2001/XMLSchema#nonNegativeInteger>";
    graph.add("urn:one", "owl:maxCardinality", one);
    graph.add("urn:x", "rdf:type", "urn:one");
    let mut text = graph.text();
    let rdf_type = Statements::expand("rdf:type");
    for i in 0..MEMBERS {
        writeln!(text, "<urn:m{i}> {rdf_type} <urn:c> .").unwrap();
        writeln!(text, "<urn:m{i}> <urn:first> <urn:same> .").unwrap();
        writeln!(text, "<urn:m{i}> <urn:last> <urn:n{}> .", i % 2).unwrap();
        writeln!(text, "<urn:x> <urn:p> <urn:v{i}> .").unwrap();
    }
    for options in OPTIONS {
        let output = input.run(&text, &[&["--rules", "owl-equality"], options].concat());
        let errors = errors(&output);
        assert!(output.status.success(), "{errors}");
        let links = String::from_utf8_lossy(&output.stdout);
        let links = links.lines().filter(|line| line.contains("#sameAs"));
        assert_eq!(links.count(), 2 * MEMBERS - 3, "{options:?}");
        let by_key =
            format!("{MEMBERS} names combined because of the key <urn:first>, <urn:last>\n");
        assert!(errors.contains(&by_key), "{errors}");
        let by_value =
            format!("{MEMBERS} names combined because of a restriction to one value of <urn:p>\n");
        assert!(errors.contains(&by_value), "{errors}");
    }
}

#[test]
fn values_that_differ_are_a_finding() {
    let input = Input::new();
    let mut graph = Statements::default();
    let number = |n: u8| format!("\"{n}\"^^<http://www.w3.org/2001/XMLSchema#integer>");
    graph.add("urn:one", "owl:onProperty", "urn:age");
    graph.add("urn:one", "owl:maxCardinality", &number(1));
    graph.add("urn:x", "rdf:type", "urn:one");
    graph.add("urn:x", "urn:age", &number(41));
    graph.add("urn:x", "urn:age", &number(42));
    let output = input.run(&graph.text(), &["--rules", "owl-equality"]);
    assert!(output.status.success());
    let report = errors(&output);
    assert!(report.contains("1 data quality finding"), "{report}");
    let strict = input.run(&graph.text(), &["--strict", "--rules", "owl-equality"]);
    assert!(!strict.status.success());
}

#[test]
fn a_malformed_key_is_reported_and_not_used() {
    let input = Input::new();
    let mut graph = Statements::default();
    key(&mut graph, &["urn:p", "urn:q"]);
    graph.add("urn:l1", "rdf:first", "urn:r");
    for name in ["urn:a", "urn:b"] {
        graph.add(name, "rdf:type", "urn:c");
        graph.add(name, "urn:p", "urn:1");
        graph.add(name, "urn:q", "urn:2");
        graph.add(name, "urn:r", "urn:3");
    }
    let output = input.run(&graph.text(), &["--rules", "owl-equality"]);
    assert!(output.status.success());
    let notice = errors(&output);
    assert!(
        notice.contains("1 OWL list with several values or next items"),
        "{notice}"
    );
    assert!(!String::from_utf8_lossy(&output.stdout).contains("#sameAs"));
    let strict = input.run(&graph.text(), &["--strict", "--rules", "owl-equality"]);
    assert!(!strict.status.success());
    assert!(errors(&strict).contains("malformed list"), "{strict:?}");
}

/// The links between the names of an output.
fn links(output: &Output) -> Vec<String> {
    assert!(output.status.success(), "{output:?}");
    let text = std::str::from_utf8(&output.stdout).unwrap();
    let same_as = Statements::expand("owl:sameAs");
    let links = text.lines().filter(|line| line.contains(&same_as));
    links.map(|line| line.replace(&same_as, "=")).collect()
}

/// Only members with a shared value for every property of the key are the same, and a
/// shared value can have another spelling.
#[test]
fn a_key_needs_a_shared_value_for_every_property() {
    const NUMBER: &str = "http://www.w3.org/2001/XMLSchema#integer";
    let input = Input::new();
    let mut graph = Statements::default();
    key(&mut graph, &["urn:p", "urn:q"]);
    let mut member = |name: &str, p: &str, q: &[&str]| {
        graph.add(name, "rdf:type", "urn:c");
        graph.add(name, "urn:p", p);
        for q in q {
            graph.add(name, "urn:q", q);
        }
    };
    // They share one of several values.
    member("urn:a1", "urn:1", &["urn:2", "urn:3"]);
    member("urn:a2", "urn:1", &["urn:3", "urn:4"]);
    // One value is missing, for one or for both.
    member("urn:b1", "urn:5", &["urn:6"]);
    member("urn:b2", "urn:5", &[]);
    member("urn:b3", "urn:5", &[]);
    // Only one property has a shared value.
    member("urn:c1", "urn:7", &["urn:8"]);
    member("urn:c2", "urn:7", &["urn:9"]);
    // The same number, written in two ways.
    member("urn:d1", "urn:10", &[&format!("\"1\"^^<{NUMBER}>")]);
    member("urn:d2", "urn:10", &[&format!("\"01\"^^<{NUMBER}>")]);
    // The same key, but one is no member of the class.
    member("urn:e1", "urn:11", &["urn:12"]);
    graph.add("urn:e2", "urn:p", "urn:11");
    graph.add("urn:e2", "urn:q", "urn:12");
    for options in OPTIONS {
        let output = input.run(&graph.text(), options);
        let expected = ["<urn:a2> = <urn:a1> .", "<urn:d2> = <urn:d1> ."];
        assert_eq!(links(&output), expected, "{options:?}");
        let notice = "4 names combined because of the key <urn:p>, <urn:q>\n";
        assert!(errors(&output).contains(notice), "{output:?}");
        for private in ["<urn:3>", "\"1\"", "\"01\""] {
            assert!(!errors(&output).contains(private), "a value is private");
        }
        assert!(errors(&output).contains("1 value is written in several ways"));
    }
}

/// A restriction of one property allows one value for its own members only.
#[test]
fn a_restriction_holds_for_its_members_and_its_class_of_values() {
    let one = "\"1\"^^<http://www.w3.org/2001/XMLSchema#nonNegativeInteger>";
    let input = Input::new();
    let mut graph = Statements::default();
    graph.add("urn:one", "owl:onProperty", "urn:p");
    graph.add("urn:one", "owl:maxQualifiedCardinality", one);
    graph.add("urn:one", "owl:onClass", "urn:d");
    graph.add("urn:x", "rdf:type", "urn:one");
    for name in ["urn:x", "urn:y"] {
        for value in ["urn:v1", "urn:v2", "urn:v3"] {
            graph.add(name, "urn:p", value);
        }
    }
    graph.add("urn:v1", "rdf:type", "urn:d");
    graph.add("urn:v3", "rdf:type", "urn:d");
    let output = input.run(&graph.text(), &[]);
    assert_eq!(links(&output), ["<urn:v3> = <urn:v1> ."]);
    let notice = "2 names combined because of a restriction to one value of <urn:p>\n";
    assert!(errors(&output).contains(notice), "{output:?}");
    // The property is functional anyway, which says more.
    graph.add("urn:p", "rdf:type", "owl:FunctionalProperty");
    let output = input.run(&graph.text(), &[]);
    let notice = "3 names combined because of the property <urn:p>\n";
    assert!(errors(&output).contains(notice), "{output:?}");
}

/// Two members that are stated to be different stay apart, which is a finding, and the
/// others with the key are the same.
#[test]
fn members_that_differ_stay_apart() {
    let input = Input::new();
    let mut graph = Statements::default();
    key(&mut graph, &["urn:p"]);
    for name in ["urn:a", "urn:b"] {
        graph.add(name, "rdf:type", "urn:c");
        graph.add(name, "urn:p", "urn:1");
    }
    graph.add("urn:a", "owl:differentFrom", "urn:b");
    for options in OPTIONS {
        let output = input.run(&graph.text(), options);
        assert!(links(&output).is_empty(), "{output:?}");
        assert!(errors(&output).contains("1 data quality finding"));
        assert!(!errors(&output).contains("combined"), "{output:?}");
    }
    let strict = input.run(&graph.text(), &["--strict"]);
    assert!(!strict.status.success());
}

/// The notice has the keys with the most names, over all graphs.
#[test]
fn keys_of_several_graphs_are_listed_by_their_names() {
    let mut text =
        String::from("@prefix : <urn:> . @prefix owl: <http://www.w3.org/2002/07/owl#> .\n");
    for graph in 0..7 {
        writeln!(text, ":g{graph} {{ :c owl:hasKey ( :p{graph} :q ) .").unwrap();
        for member in 0..graph + 2 {
            writeln!(text, ":m{member} a :c ; :p{graph} 1 ; :q 2 .").unwrap();
        }
        writeln!(text, "}}").unwrap();
    }
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("input.trig");
    std::fs::write(&path, text).unwrap();
    for options in OPTIONS {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .args(["--no-metadata", "--output-format", "nq"])
            .args(options)
            .arg(&path)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let lines = errors(&output)
            .lines()
            .filter(|line| line.contains("combined because"));
        let mut expected: Vec<_> = (2..7)
            .rev()
            .map(|graph| {
                format!(
                    "{} names combined because of the key <urn:p{graph}>, <urn:q>",
                    graph + 2
                )
            })
            .collect();
        expected.push(
            "  and names combined because of 2 more properties, restrictions or keys".to_owned(),
        );
        assert_eq!(lines.collect::<Vec<_>>(), expected, "{options:?}");
    }
}

/// A key can have any number of properties, and members can share several values of each.
#[test]
fn a_long_key_is_used_and_the_notice_stays_short() {
    for (length, shown, others) in [(32, 32, ""), (33, 5, " and 28 more properties")] {
        let input = Input::new();
        let mut graph = Statements::default();
        let properties: Vec<_> = (0..length).map(|i| format!("urn:p{i:02}")).collect();
        let properties: Vec<_> = properties.iter().map(String::as_str).collect();
        key(&mut graph, &properties);
        for name in ["urn:a", "urn:b", "urn:c1"] {
            graph.add(name, "rdf:type", "urn:c");
            for property in &properties {
                // The last one is different in the last property only.
                let is_other = name == "urn:c1" && *property == properties[length - 1];
                for value in ["urn:1", "urn:2"] {
                    let value = if is_other { "urn:3" } else { value };
                    graph.add(name, property, value);
                }
            }
        }
        for options in OPTIONS {
            let output = input.run(&graph.text(), options);
            assert_eq!(links(&output), ["<urn:b> = <urn:a> ."], "{options:?}");
            let names: Vec<_> = properties.iter().map(|name| format!("<{name}>")).collect();
            let names = names[..shown].join(", ");
            let notice = format!("2 names combined because of the key {names}{others}\n");
            assert!(errors(&output).contains(&notice), "{output:?}");
            assert!(!errors(&output).contains("too long"), "{output:?}");
        }
    }
}
