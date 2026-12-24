//! The W3C SPARQL 1.2 RL test suite, as its manifests describe it.
use inference_engine::sparql_rl::{CheckError, ParseOptions, RuleLimits, RuleSet};
use oxrdf::{Graph, NamedNodeRef, NamedOrBlankNodeRef, TermRef, vocab::rdf};
use oxttl::TurtleParser;
use std::path::{Path, PathBuf};

const MF: &str = "http://www.w3.org/2001/sw/DataAccess/tests/test-manifest#";
const SRLT: &str = "http://www.w3.org/ns/sparql-rl-tests#";
const BASE: &str = "https://w3c.github.io/rdf-tests/sparql-rl/";

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sparql12-rl")
}

/// One entry of a manifest.
pub struct Case {
    pub name: String,
    #[allow(dead_code, reason = "each test program uses some of this module")]
    pub kind: String,
    /// The rule file, relative to the suite.
    pub rules: String,
    /// The graph of an evaluation test, and the triples that the rules add to it.
    #[allow(dead_code, reason = "each test program uses some of this module")]
    pub graphs: Option<[String; 2]>,
}
impl Case {
    pub fn text(&self) -> String {
        let bytes = std::fs::read(root().join(&self.rules)).unwrap();
        String::from_utf8(bytes).unwrap_or_else(|_| panic!("{} is not UTF-8", self.rules))
    }
    pub fn parse(&self) -> Result<RuleSet, String> {
        let options = ParseOptions {
            base: Some(format!("{BASE}{}", self.rules).parse().unwrap()),
            ..ParseOptions::default()
        };
        RuleSet::parse(&self.text(), &options, &RuleLimits::standard())
            .map_err(|error| error.to_string())
    }
    #[allow(dead_code, reason = "each test program uses some of this module")]
    pub fn check(&self) -> Result<(), CheckError> {
        let rules = self
            .parse()
            .unwrap_or_else(|error| panic!("{}: {error}", self.rules));
        rules.check(&RuleLimits::standard()).map(|_| ())
    }
}

/// The entries of one manifest, in its order.
pub fn cases(group: &str) -> Vec<Case> {
    let file = root().join(group).join("manifest.ttl");
    let base = format!("{BASE}{group}/manifest.ttl");
    let text = std::fs::read(file).unwrap();
    let parser = TurtleParser::new().with_base_iri(&base).unwrap();
    let graph: Graph = parser.for_slice(&text).map(Result::unwrap).collect();
    let mf = |name: &str| format!("{MF}{name}");
    let object = |subject: NamedOrBlankNodeRef<'_>, predicate: &str| {
        let predicate = NamedNodeRef::new(predicate).unwrap();
        graph
            .object_for_subject_predicate(subject, predicate)
            .map(TermRef::into_owned)
    };
    let manifest = NamedNodeRef::new(&base).unwrap();
    let mut cases = Vec::new();
    let mut list = object(manifest.into(), &mf("entries")).unwrap();
    while let oxrdf::Term::BlankNode(cell) = &list {
        let cell = cell.as_ref().into();
        let oxrdf::Term::NamedNode(entry) = object(cell, rdf::FIRST.as_str()).unwrap() else {
            panic!("an entry of {group} has no IRI");
        };
        let entry = entry.as_ref();
        let kind = object(entry.into(), rdf::TYPE.as_str()).unwrap();
        let oxrdf::Term::NamedNode(kind) = kind else {
            panic!("{entry} has no type");
        };
        let file = |term: Option<oxrdf::Term>| match term {
            Some(oxrdf::Term::NamedNode(file)) => file.as_str().strip_prefix(BASE).unwrap().into(),
            other => panic!("{entry} names no file but {other:?}"),
        };
        let action = object(entry.into(), &mf("action"));
        let (rules, graphs) = match &action {
            Some(oxrdf::Term::BlankNode(action)) => {
                let part = |name: &str| object(action.as_ref().into(), &format!("{SRLT}{name}"));
                let result = object(entry.into(), &mf("result"));
                (
                    file(part("ruleset")),
                    Some([file(part("data")), file(result)]),
                )
            }
            _ => (file(action), None),
        };
        cases.push(Case {
            name: entry.as_str().to_owned(),
            kind: kind.as_str().strip_prefix(SRLT).unwrap().to_owned(),
            rules,
            graphs,
        });
        list = object(cell, rdf::REST.as_str()).unwrap();
    }
    cases
}
