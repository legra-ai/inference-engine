//! The W3C tests for SHACL Inference Rules, unmodified.
//!
//! `later.txt` names each case that needs something of a later slice (ADR 0026).
#![cfg(feature = "cli")]
mod engine_support;
use engine_support::Batches;
use inference_engine::{
    engine::{Collected, Engine, FindingKind, RunEnd, Severity},
    shacl::ShapesGraph,
};
use oxttl::TurtleParser;
use rdf_structural_model::{GraphName, Quad, Subject, Term, Triple};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
};

const BASE: &str = "http://w3c.test/";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const SH: &str = "http://www.w3.org/ns/shacl#";
const SHT: &str = "http://www.w3.org/ns/shacl-test#";
const MF: &str = "http://www.w3.org/2001/sw/DataAccess/tests/test-manifest#";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shacl-inference-rules")
}
/// A file in N-Triples terms, and as statements.
struct File {
    triples: Vec<[String; 3]>,
    quads: Vec<Quad>,
}
impl File {
    fn read(name: &str) -> Self {
        let text = std::fs::read(root().join("tests").join(name)).unwrap();
        let parser = TurtleParser::new().lenient();
        let parser = parser.with_base_iri(format!("{BASE}{name}")).unwrap();
        let mut lines = String::new();
        let mut triples = Vec::new();
        for triple in parser.for_slice(&text) {
            let triple = triple.unwrap_or_else(|error| panic!("{name}: {error}"));
            lines += &format!("{triple} .\n");
            triples.push([
                triple.subject.to_string(),
                triple.predicate.to_string(),
                triple.object.to_string(),
            ]);
        }
        Self {
            triples,
            quads: engine_support::Reader::new().quads(&lines),
        }
    }
    fn one(&self, subject: &str, property: &str) -> Option<&str> {
        let property = format!("<{property}>");
        let mut about = self.triples.iter();
        let found = about.find(|[s, p, _]| s == subject && *p == property);
        found.map(|[.., object]| object.as_str())
    }
    fn list<'a>(&'a self, mut cell: &'a str) -> Vec<&'a str> {
        let mut members = Vec::new();
        while let Some(first) = self.one(cell, &format!("{RDF}first")) {
            members.push(first);
            cell = self.one(cell, &format!("{RDF}rest")).unwrap();
        }
        members
    }
    fn shapes(&self) -> ShapesGraph {
        let mut shapes = ShapesGraph::default();
        for quad in &self.quads {
            let triple: &Triple = quad.triple();
            let subject = node(triple.subject());
            shapes
                .insert(subject, triple.predicate().clone(), triple.object().clone())
                .unwrap();
        }
        shapes
    }
}
fn node(subject: &Subject) -> Term {
    match subject {
        Subject::Iri(iri) => Term::Iri(iri.clone()),
        Subject::BlankNode(node) => Term::BlankNode(node.clone()),
        Subject::Extension(never) => match *never {},
    }
}
/// Statements whose blank nodes all look the same.
type Facts = Vec<[String; 3]>;
fn plain(quads: &[Quad]) -> Facts {
    let plain = |term: &Term| match term {
        Term::BlankNode(_) => "_:".to_owned(),
        Term::Iri(iri) => format!("<{iri}>"),
        term => format!("{term:?}"),
    };
    let rows = quads.iter().map(|quad| {
        assert_eq!(*quad.graph(), GraphName::Default);
        let triple = quad.triple();
        let predicate = Term::Iri(triple.predicate().clone());
        [
            plain(&node(triple.subject())),
            plain(&predicate),
            plain(triple.object()),
        ]
    });
    let mut facts: Facts = rows.collect();
    facts.sort_unstable();
    facts
}
/// What rules can use and a validation cannot yet.
const VALIDATED: [&str; 2] = [
    "sh:values is not supported yet",
    "sh:defaultValue is not supported yet",
];
#[derive(Debug, Eq, PartialEq)]
enum Expected {
    Failure,
    Facts(Facts),
    Report { conforms: bool, results: usize },
}
struct Suite {
    files: BTreeMap<String, File>,
}
impl Suite {
    fn read() -> Self {
        let mut files = BTreeMap::new();
        for folder in ["", "rdfs/"] {
            for entry in std::fs::read_dir(root().join("tests").join(folder)).unwrap() {
                let name = entry.unwrap().file_name().into_string().unwrap();
                if name.ends_with(".ttl") {
                    let name = format!("{folder}{name}");
                    let file = File::read(&name);
                    files.insert(name, file);
                }
            }
        }
        Self { files }
    }
    fn file(&self, term: &str) -> &File {
        let name = term.trim_matches(['<', '>']).strip_prefix(BASE).unwrap();
        &self.files[name]
    }
    fn expected(&self, file: &File, case: &str) -> Expected {
        let result = file.one(case, &format!("{MF}result")).unwrap();
        if result == format!("<{SHT}Failure>") {
            return Expected::Failure;
        }
        if let Some(conforms) = file.one(result, &format!("{SH}conforms")) {
            let results = format!("<{SH}result>");
            let results = file
                .triples
                .iter()
                .filter(|[s, p, _]| s == result && *p == results);
            return Expected::Report {
                conforms: conforms.starts_with("\"true\""),
                results: results.count(),
            };
        }
        if result.starts_with(&format!("<{BASE}")) {
            return Expected::Facts(plain(&self.file(result).quads));
        }
        let rows = file.list(result).into_iter();
        let rows = rows.map(|row| file.list(row).join(" ") + " .\n");
        let quads = engine_support::Reader::new().quads(&rows.collect::<String>());
        Expected::Facts(plain(&quads))
    }
}
/// What the engine does with a case. The error says why it cannot run.
async fn found(
    data: &File,
    shapes: Option<&File>,
    is_validation: bool,
) -> Result<Expected, String> {
    let mut engine = Engine::new().rule_sets([]);
    if let Some(shapes) = shapes {
        engine = engine.shapes(shapes.shapes());
    }
    if is_validation {
        engine = engine.findings_only();
    }
    let mut results = Collected::default();
    let end = engine.run(Batches::new(&data.quads, 100), &mut results);
    let end = end.await.map_err(|error| error.to_string())?;
    assert!(matches!(end, RunEnd::Complete(_)));
    let unused = results
        .findings
        .iter()
        .find(|f| f.kind == FindingKind::UnusedRules);
    if let Some(unused) = unused {
        return Err(unused.message.clone());
    }
    if is_validation {
        let violations = results.findings.iter();
        let violations = violations.filter(|f| f.kind.severity() == Severity::Violation);
        let results = violations.count();
        return Ok(Expected::Report {
            conforms: results == 0,
            results,
        });
    }
    Ok(Expected::Facts(plain(&results.facts)))
}

#[tokio::test]
async fn the_w3c_cases_have_the_expected_results() {
    let later = std::fs::read_to_string(root().join("later.txt")).unwrap();
    // The case, and the slice and the construct that it waits for.
    let later: HashMap<_, _> = later
        .lines()
        .filter_map(|line| line.split_once(' '))
        .collect();
    let suite = Suite::read();
    let (mut passed, mut unexpected, mut waiting) = (0, Vec::new(), BTreeSet::new());
    for (name, file) in &suite.files {
        for [case, property, kind] in &file.triples {
            let is_validation = *kind == format!("<{SHT}Validate>");
            if *property != format!("<{RDF}type>")
                || !is_validation && *kind != format!("<{SHT}Infer>")
            {
                continue;
            }
            let id = case.trim_matches(['<', '>']).rsplit('/').next().unwrap();
            let label = match name.rsplit_once('/') {
                Some((folder, _)) => format!("{folder}/{id}"),
                None => id.to_owned(),
            };
            let action = file.one(case, &format!("{MF}action")).unwrap();
            let graph = |part: &str| suite.file(file.one(action, &format!("{SHT}{part}")).unwrap());
            let (data, shapes) = (graph("dataGraph"), graph("shapesGraph"));
            let expected = suite.expected(file, case);
            let mut apart = found(data, Some(shapes), is_validation).await;
            if let Err(error) = &apart
                && VALIDATED.iter().any(|part| error.contains(part))
            {
                // Shapes of their own also check the data. Those of the input can be left out.
                assert!(std::ptr::eq(data, shapes), "{label}: {error}");
                apart = found(data, None, is_validation).await;
            } else if std::ptr::eq(data, shapes) {
                // The rules are the same if the input has them.
                let own = found(data, None, is_validation).await;
                if own.as_ref().ok() != apart.as_ref().ok() {
                    let both = format!("{label}: {own:?} in the input, and {apart:?} apart");
                    unexpected.push(both);
                }
            }
            let is_later = later.contains_key(label.as_str());
            let outcome = match (&apart, &expected) {
                (Ok(found), expected) if found == expected => Ok(()),
                (Err(error), Expected::Failure) if !error.contains("not supported yet") => {
                    println!("{label}: {error}");
                    Ok(())
                }
                _ => Err(format!("{label}: {apart:?}, not {expected:?}")),
            };
            match outcome {
                Ok(()) if is_later => {
                    unexpected.push(format!("{label} is in later.txt and passes"));
                }
                Ok(()) => passed += 1,
                Err(_) if is_later => _ = waiting.insert(label),
                Err(error) => unexpected.push(error),
            }
        }
    }
    println!("{passed} cases pass, and {} wait", waiting.len());
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
    let known: BTreeSet<_> = later.keys().map(|label| (*label).to_owned()).collect();
    assert_eq!(waiting, known, "later.txt names cases that do not exist");
    assert_eq!(passed + waiting.len(), 49);
}
