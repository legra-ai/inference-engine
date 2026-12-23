//! A small graph for each of the 78 rules of OWL 2 RL, and what the rule makes of it.
#![allow(dead_code, reason = "each test uses some of this")]
mod classes;
mod equality;
mod properties;
mod schema;
use oxttl::TurtleParser;
use std::{
    collections::BTreeSet,
    io::Write,
    process::{Command, Output, Stdio},
};

/// The five rule sets that are OWL 2 RL together.
pub const BLOCKS: [&str; 5] = [
    "rdfs",
    "owl-relational",
    "owl-equality",
    "owl-consistency",
    "owl-lists",
];

pub enum Conclusion {
    /// Statements that follow.
    Facts(&'static [&'static str]),
    /// The rule concludes `false`: the kind of the finding.
    Contradiction(&'static str),
}
pub struct Case {
    /// The name of the rule in the standard.
    pub rule: &'static str,
    /// The rule sets that have it. Without them the conclusion is not there.
    pub blocks: &'static [&'static str],
    pub premise: &'static str,
    pub conclusion: Conclusion,
}
impl Case {
    /// Every rule, in the order of tables 4 to 9.
    pub fn all() -> impl Iterator<Item = &'static Self> {
        let first = equality::CASES.iter().chain(&properties::CASES);
        first.chain(&classes::CASES).chain(&schema::CASES)
    }
    /// The five rule sets but for those with this rule.
    pub fn others(&self) -> String {
        let others = BLOCKS.iter().filter(|block| {
            // These two bring the RDFS rules that OWL 2 RL repeats.
            let repeats = ["owl-relational", "owl-lists"].contains(block);
            !self.blocks.contains(block) && !(repeats && self.blocks == ["rdfs"])
        });
        others.copied().collect::<Vec<_>>().join(",")
    }
}

/// Runs the command with Turtle as its input, unless the options say otherwise.
pub struct Engine;
impl Engine {
    const PREFIXES: &str = "@prefix : <urn:x:> .
@prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
";
    pub fn run(options: &[&str], turtle: &str) -> Output {
        let defaults = [["--input-format", "ttl"], ["--output-format", "nt"]];
        let is_open = |[name, _]: &[&str; 2]| !options.contains(name);
        let defaults = defaults.into_iter().filter(is_open).flatten();
        let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .args(options)
            .args(defaults)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let text = format!("{}{turtle}", Self::PREFIXES);
        // Refused options end the command before it reads.
        let _ = child.stdin.take().unwrap().write_all(text.as_bytes());
        child.wait_with_output().unwrap()
    }
    /// The output of a run that succeeds, by lines.
    pub fn lines(options: &[&str], turtle: &str) -> BTreeSet<String> {
        let output = Self::run(options, turtle);
        assert!(output.status.success(), "{options:?}: {output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        text.lines().map(str::to_owned).collect()
    }
    /// The facts of a run that succeeds, without metadata.
    pub fn facts(options: &[&str], turtle: &str) -> BTreeSet<String> {
        Self::lines(&[options, &["--no-metadata"]].concat(), turtle)
    }
    /// What the command prints on stderr.
    pub fn notes(options: &[&str], turtle: &str) -> String {
        let output = Self::run(options, turtle);
        assert!(output.status.success(), "{options:?}: {output:?}");
        String::from_utf8(output.stderr).unwrap()
    }
    /// A statement in the abbreviated syntax of a case, as the output has it.
    pub fn line(statement: &str) -> String {
        let text = format!("{}{statement} .", Self::PREFIXES);
        let triple = TurtleParser::new().for_slice(&text).next().unwrap();
        format!("{} .", triple.unwrap())
    }
}
