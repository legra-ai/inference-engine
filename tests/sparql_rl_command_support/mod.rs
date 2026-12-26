//! Runs the command with rule files and data of a test.
use std::{
    collections::BTreeSet,
    path::Path,
    process::{Command, Output},
};
use tempfile::TempDir;

pub const PREFIXES: &str = "PREFIX : <http://example.org/>
PREFIX owl: <http://www.w3.org/2002/07/owl#>
PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
PREFIX rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#>
PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>
";

/// A folder with the files of one test.
pub struct Scene(TempDir);
impl Scene {
    /// Each file has the prefixes before its text.
    pub fn new(files: &[(&str, &str)]) -> Self {
        let scene = Self(tempfile::tempdir().unwrap());
        for (name, text) in files {
            scene.write(name, &format!("{PREFIXES}{text}"));
        }
        scene
    }
    pub fn path(&self) -> &Path {
        self.0.path()
    }
    pub fn write(&self, name: &str, text: &str) {
        std::fs::write(self.path().join(name), text).unwrap();
    }
    pub fn run(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .current_dir(self.path())
            .args(arguments)
            .output()
            .unwrap()
    }
    /// The facts of a run without metadata, in N-Quads, with short names.
    pub fn facts(&self, arguments: &[&str]) -> BTreeSet<String> {
        let output = self.run(&[&["--no-metadata", "-q"], arguments].concat());
        let errors = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{arguments:?}: {errors}");
        Self::read(output.stdout)
    }
    /// Facts in N-Quads, with short names.
    pub fn read(output: Vec<u8>) -> BTreeSet<String> {
        let facts = String::from_utf8(output).unwrap();
        facts.lines().map(Self::short).collect()
    }
    fn short(fact: &str) -> String {
        fact.trim_end_matches(" .")
            .replace("http://www.w3.org/2001/XMLSchema#", "xsd:")
            .replace("http://www.w3.org/2002/07/owl#", "owl:")
            .replace("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "rdf:")
            .replace("http://www.w3.org/2000/01/rdf-schema#", "rdfs:")
            .replace("http://example.org/", ":")
            .replace(['<', '>'], "")
            .replace("^^xsd:integer", "")
    }
    /// The message of a run that writes nothing.
    #[allow(dead_code, reason = "not every test program needs it")]
    pub fn refusal(&self, arguments: &[&str]) -> String {
        let output = self.run(arguments);
        assert!(!output.status.success(), "{arguments:?}");
        assert!(output.stdout.is_empty(), "{arguments:?}");
        String::from_utf8(output.stderr).unwrap()
    }
}

/// Facts as the command's output is read here.
#[allow(dead_code, reason = "not every test program needs it")]
pub fn set<const N: usize>(facts: [&str; N]) -> BTreeSet<String> {
    facts.map(str::to_owned).into()
}
/// The facts with some property.
#[allow(dead_code, reason = "not every test program needs it")]
pub fn about(facts: &BTreeSet<String>, property: &str) -> BTreeSet<String> {
    let property = format!(" {property} ");
    let facts = facts.iter().filter(|fact| fact.contains(&property));
    facts.cloned().collect()
}
