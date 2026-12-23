//! The W3C cases of OWL 2 with profile RL and the RDF-based semantics.
use oxrdf::{Dataset, GraphNameRef, NamedNode, Quad, Term};
use oxrdfio::{RdfFormat, RdfParser};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

/// What a case asks of its premise.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "kebab-case")]
pub enum Check {
    Consistent,
    Inconsistent,
    Entails,
    EntailsNot,
}
#[derive(Deserialize)]
pub struct Case {
    pub name: String,
    pub folder: String,
    pub checks: Vec<Check>,
}
#[derive(Deserialize)]
pub struct Corpus {
    pub cases: Vec<Case>,
    sha256: BTreeMap<String, String>,
}
impl Corpus {
    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owl2-rl")
    }
    pub fn new() -> Self {
        let text = fs::read(Self::root().join("provenance.json")).unwrap();
        serde_json::from_slice(&text).unwrap()
    }
    /// Panics unless each file is the one that was copied from W3C, and no other is there.
    pub fn verify(&self) {
        let root = Self::root();
        for (name, expected) in &self.sha256 {
            let digest = Sha256::digest(fs::read(root.join(name)).unwrap());
            let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
            assert_eq!(digest, *expected, "{name}");
        }
        let mut found = BTreeSet::new();
        for folder in fs::read_dir(root.join("cases")).unwrap() {
            let folder = folder.unwrap();
            for file in fs::read_dir(folder.path()).unwrap() {
                let [folder, file] = [folder.file_name(), file.unwrap().file_name()]
                    .map(|name| name.into_string().unwrap());
                found.insert(format!("cases/{folder}/{file}"));
            }
        }
        assert!(self.sha256.keys().eq(&found));
    }
}
impl Case {
    /// The graph that the closure of the premise is in, when all cases are in one run.
    fn graph(&self) -> NamedNode {
        NamedNode::new(format!("urn:case:{}", self.folder)).unwrap()
    }
    fn parse(&self, format: RdfFormat, path: &Path) -> Vec<Quad> {
        let parser = RdfParser::from_format(format)
            .with_base_iri("http://example.org/base")
            .unwrap()
            .with_default_graph(self.graph())
            .rename_blank_nodes();
        let text = fs::read(path).unwrap();
        parser.for_slice(&text).map(Result::unwrap).collect()
    }
    fn read(&self, file: &str) -> Option<Vec<Quad>> {
        let path = Corpus::root().join("cases").join(&self.folder).join(file);
        path.exists().then(|| self.parse(RdfFormat::RdfXml, &path))
    }
    /// The premise with what it imports. Three cases are not in RDF at W3C, and have the
    /// same axioms in Turtle here.
    pub fn premise(&self) -> Vec<Quad> {
        let mut premise = self.read("premise.rdf").unwrap_or_else(|| {
            let file = format!("converted/{}.ttl", self.folder);
            self.parse(RdfFormat::Turtle, &Corpus::root().join(file))
        });
        premise.extend(self.read("import.rdf").into_iter().flatten());
        premise
    }
    /// The graph that follows, or does not.
    pub fn goal(&self, check: Check) -> Option<Goal> {
        let file = match check {
            Check::Entails => "conclusion.rdf",
            Check::EntailsNot => "nonconclusion.rdf",
            Check::Consistent | Check::Inconsistent => return None,
        };
        Some(Goal(self.read(file).unwrap()))
    }
}

/// A graph whose blank nodes stand for any term.
pub struct Goal(Vec<Quad>);
impl Goal {
    pub fn follows_from(&self, closure: &Dataset) -> bool {
        Self::matches(closure, self.0.iter().collect(), &BTreeMap::new())
    }
    /// The term that is meant, if it is known.
    fn meant(term: Term, bound: &BTreeMap<String, Term>) -> Option<Term> {
        match term {
            Term::BlankNode(node) => bound.get(node.as_str()).cloned(),
            term => Some(term),
        }
    }
    fn matches(closure: &Dataset, mut goals: Vec<&Quad>, bound: &BTreeMap<String, Term>) -> bool {
        let ends = |goal: &Quad| [Term::from(goal.subject.clone()), goal.object.clone()];
        let known = |goal: &&Quad| {
            let ends = ends(goal).map(|term| Self::meant(term, bound).is_some());
            ends.into_iter().filter(|known| *known).count()
        };
        // The goal with the fewest candidates comes first.
        let next = (0..goals.len()).max_by_key(|index| known(&goals[*index]));
        let Some(next) = next else {
            return true;
        };
        let goal = goals.swap_remove(next);
        let graph = GraphNameRef::from(&goal.graph_name);
        let facts = closure.quads_for_predicate(&goal.predicate);
        facts.filter(|fact| fact.graph_name == graph).any(|fact| {
            let mut bound = bound.clone();
            let found = [
                Term::from(fact.subject.into_owned()),
                fact.object.into_owned(),
            ];
            let fits = ends(goal).into_iter().zip(found).all(|(term, found)| {
                let meant = Self::meant(term.clone(), &bound);
                if let (Term::BlankNode(node), None) = (term, &meant) {
                    bound.insert(node.as_str().to_owned(), found);
                    return true;
                }
                meant == Some(found)
            });
            fits && Self::matches(closure, goals.clone(), &bound)
        })
    }
}

/// Runs the command with OWL 2 RL.
pub struct Engine;
impl Engine {
    fn run(arguments: &[&str], input: &[Quad]) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .args(arguments)
            .args(["--rules", "owl2-rl", "--input-format", "nq", "--quiet"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let text: String = input.iter().map(|quad| format!("{quad} .\n")).collect();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
    /// Whether the rules find a contradiction in a premise.
    pub fn refutes(premise: &[Quad]) -> bool {
        let output = Self::run(&["check"], premise);
        match output.status.code() {
            Some(0) => false,
            Some(1) => true,
            _ => panic!("{output:?}"),
        }
    }
    /// All facts that follow from some premises, each in a graph of its own.
    pub fn closure(premises: &[Quad]) -> Dataset {
        let options = "--no-metadata --include-axioms --same-as expanded --output-format nq";
        let output = Self::run(&options.split(' ').collect::<Vec<_>>(), premises);
        assert!(output.status.success(), "{output:?}");
        let parser = RdfParser::from_format(RdfFormat::NQuads);
        parser
            .for_slice(&output.stdout)
            .map(Result::unwrap)
            .collect()
    }
}
