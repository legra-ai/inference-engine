//! The command takes literals with the same value as one term.
#![cfg(feature = "cli")]
mod naive;
mod owl_support;
mod same_as_support;
use same_as_support::Statements;
use std::process::{Command, Output, Stdio};

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

/// Statements about some properties and values, where one value can have two spellings.
struct Row {
    /// What the case is about.
    name: &'static str,
    statements: &'static [[&'static str; 3]],
    /// The two spellings. The statements name them `$first` and `$second`.
    spellings: [(&'static str, &'static str); 2],
    /// A statement that follows, in either direction, or `None` for a contradiction.
    follows: Option<[&'static str; 3]>,
}
/// The table in the context of ADR 0021.
const ROWS: [Row; 4] = [
    Row {
        name: "an inverse functional property",
        statements: &[
            ["urn:code", "rdf:type", "owl:InverseFunctionalProperty"],
            ["urn:a", "urn:code", "$first"],
            ["urn:b", "urn:code", "$second"],
        ],
        spellings: [("1", "integer"), ("01", "integer")],
        follows: Some(["urn:a", "owl:sameAs", "urn:b"]),
    },
    Row {
        name: "a key",
        statements: &[
            ["urn:c", "owl:hasKey", "urn:list"],
            ["urn:list", "rdf:first", "urn:key"],
            ["urn:list", "rdf:rest", "rdf:nil"],
            ["urn:a", "rdf:type", "urn:c"],
            ["urn:b", "rdf:type", "urn:c"],
            ["urn:a", "urn:key", "$first"],
            ["urn:b", "urn:key", "$second"],
        ],
        spellings: [("7", "integer"), ("7.0", "decimal")],
        follows: Some(["urn:a", "owl:sameAs", "urn:b"]),
    },
    Row {
        name: "a value that a class is defined by",
        statements: &[
            ["urn:five", "owl:onProperty", "urn:size"],
            ["urn:five", "owl:hasValue", "$first"],
            ["urn:e", "urn:size", "$second"],
        ],
        spellings: [("5", "integer"), ("05", "integer")],
        follows: Some(["urn:e", "rdf:type", "urn:five"]),
    },
    Row {
        name: "disjoint properties",
        statements: &[
            ["urn:likes", "owl:propertyDisjointWith", "urn:hates"],
            ["urn:g", "urn:likes", "$first"],
            ["urn:g", "urn:hates", "$second"],
        ],
        spellings: [("3", "integer"), ("03", "integer")],
        follows: None,
    },
];
fn literal((lexical, datatype): (&str, &str)) -> String {
    format!("\"{lexical}\"^^<{XSD}{datatype}>")
}
impl Row {
    fn text(&self, spellings: [(&str, &str); 2]) -> String {
        let mut graph = Statements::default();
        for statement in self.statements {
            let [s, p, o] = statement.map(|term| match term {
                "$first" => literal(spellings[0]),
                "$second" => literal(spellings[1]),
                name => name.to_owned(),
            });
            graph.add(&s, &p, &o);
        }
        graph.text()
    }
    /// Whether the command draws the conclusion.
    fn holds(&self, input: &Input, text: &str, options: &[&str]) -> bool {
        let Some([s, p, o]) = self.follows else {
            let check = input.run(text, &[&["check"], options].concat());
            return match check.status.code() {
                Some(0) => false,
                Some(1) => {
                    assert!(errors(&check).contains("two disjoint properties"));
                    true
                }
                _ => panic!("{check:?}"),
            };
        };
        let output = input.run(text, &[&["--no-metadata"], options].concat());
        assert!(output.status.success(), "{output:?}");
        let [s, p, o] = [s, p, o].map(Statements::expand);
        let mut lines = std::str::from_utf8(&output.stdout).unwrap().lines();
        lines.any(|line| line == format!("{s} {p} {o} .") || line == format!("{o} {p} {s} ."))
    }
}

struct Input(tempfile::TempDir);
impl Input {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn run(&self, text: &str, options: &[&str]) -> Output {
        std::fs::write(self.0.path().join("d.nq"), text).unwrap();
        Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .current_dir(self.0.path())
            .args(options)
            .arg("d.nq")
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}

/// Each row of the table has the same consequences whether or not the value is written in
/// two ways.
#[test]
fn a_value_matches_whatever_its_spelling() {
    let input = Input::new();
    for row in &ROWS {
        let [first, second] = row.spellings;
        for spellings in [[first; 2], [second; 2], [first, second], [second, first]] {
            let text = row.text(spellings);
            assert!(row.holds(&input, &text, &[]), "{}: {spellings:?}", row.name);
        }
        // Another value is another term.
        let text = row.text([first, ("8", "integer")]);
        assert!(!row.holds(&input, &text, &[]), "{}", row.name);
    }
}
