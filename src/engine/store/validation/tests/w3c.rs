//! The W3C test suites for SHACL Core, unmodified.
//!
//! `later.txt` names each case that needs a construct of a later slice (ADR 0025).
use super::{Hierarchy, ShapeResults, Triple, load, validate_all};
use crate::{
    engine::{Settings, store::validation::InputShapes},
    shacl::{
        Shapes, ShapesGraph,
        tests::{blank, iri, term},
    },
};
use oxttl::TurtleParser;
use rdf_structural_model::Term;
use shacl_structural_model::ShaclPath;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
};

const BASE: &str = "http://w3c.test/";
const SH: &str = "http://www.w3.org/ns/shacl#";
const SHT: &str = "http://www.w3.org/ns/shacl-test#";
const MF: &str = "http://www.w3.org/2001/sw/DataAccess/tests/test-manifest#";
const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shacl-core")
}
/// A file, with the names that its blank nodes have in all uses.
struct File {
    triples: Vec<Triple>,
}
impl File {
    fn read(name: &str) -> Self {
        let text = std::fs::read(root().join(name)).unwrap();
        let parser = TurtleParser::new().lenient();
        let parser = parser.with_base_iri(format!("{BASE}{name}")).unwrap();
        let triples = parser.for_slice(&text).map(|triple| {
            let triple = triple.unwrap_or_else(|error| panic!("{name}: {error}"));
            let subject = match triple.subject {
                oxrdf::NamedOrBlankNode::NamedNode(node) => iri(node.as_str()),
                oxrdf::NamedOrBlankNode::BlankNode(node) => blank(&node),
            };
            [subject, iri(triple.predicate.as_str()), term(triple.object)]
        });
        Self {
            triples: triples.collect(),
        }
    }
    fn all(&self, subject: &Term, property: &str) -> Vec<&Term> {
        let property = iri(property);
        let about = self.triples.iter();
        let about = about.filter(|[s, p, _]| s == subject && *p == property);
        about.map(|[.., o]| o).collect()
    }
    fn one(&self, subject: &Term, property: &str) -> Option<&Term> {
        self.all(subject, property).first().copied()
    }
}
fn name(term: Option<&Term>) -> String {
    match term {
        None => "-".to_owned(),
        // The labels differ from file to file.
        Some(Term::BlankNode(_)) => "_:".to_owned(),
        Some(term) => super::text(term),
    }
}
/// The focus node, path, value, component, severity and shape of a result.
type Row = [String; 6];

/// The rows that a case expects. `None` if the shapes graph is to be refused.
fn expected(file: &File, report: &Term) -> Option<Vec<Row>> {
    if *report == iri(&format!("{SHT}Failure")) {
        return None;
    }
    let results = file.all(report, &format!("{SH}result"));
    let mut rows: Vec<_> = results
        .into_iter()
        .map(|result| {
            [
                "focusNode",
                "resultPath",
                "value",
                "sourceConstraintComponent",
                "resultSeverity",
                "sourceShape",
            ]
            .map(|part| name(file.one(result, &format!("{SH}{part}"))))
        })
        .collect();
    rows.sort_unstable();
    Some(rows)
}
async fn found(data: &File, shapes: &Shapes) -> Vec<Row> {
    let storage = load(Settings::default(), &[(None, &data.triples)]).await;
    rows(validate_all(&storage, shapes, Hierarchy::default()).await).await
}
/// The same for a graph that has its own shapes. `None` if they are refused.
async fn found_with_own_shapes(data: &File) -> Option<Vec<Row>> {
    let storage = load(Settings::default(), &[(None, &data.triples)]).await;
    let InputShapes { graph, hierarchy } = storage.input_shapes().await.unwrap();
    let shapes = Shapes::read(&graph)
        .inspect_err(|error| eprintln!("{error}"))
        .ok()?;
    Some(rows(validate_all(&storage, &shapes, hierarchy).await).await)
}
async fn rows(results: ShapeResults) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut reader = results.read();
    while let Some(result) = reader.next().await.unwrap() {
        let shape = result.shape();
        let path = result.path().map(|path| match &*path {
            ShaclPath::Predicate(path) => format!("<{path}>"),
            // Its nodes have other labels here.
            _ => "_:".to_owned(),
        });
        let node = |text: Option<&String>| match text {
            None => "-".to_owned(),
            Some(text) if text.starts_with("_:") => "_:".to_owned(),
            Some(text) => text.clone(),
        };
        let row = [
            node(Some(&result.focus)),
            path.unwrap_or_else(|| "-".to_owned()),
            node(result.value.as_ref()),
            format!("<{}>", result.component()),
            format!("<{}>", result.severity().as_iri()),
            name(Some(shape.id())),
        ];
        // The suites have a result as often as SHACL finds it.
        rows.extend((0..result.times()).map(|_| row.clone()));
    }
    rows.sort_unstable();
    rows
}
fn turtle_files(folder: &Path, into: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            turtle_files(&path, into);
        } else if path.extension().is_some_and(|extension| extension == "ttl") {
            let name = path.strip_prefix(root()).unwrap().to_str().unwrap();
            into.insert(name.replace('\\', "/"));
        }
    }
}

#[tokio::test]
async fn the_w3c_cases_have_the_expected_results() {
    let later = std::fs::read_to_string(root().join("later.txt")).unwrap();
    // The case, and the slice and the construct that it waits for.
    let later: BTreeMap<_, _> = later
        .lines()
        .filter_map(|line| line.split_once(' '))
        .collect();
    let mut names = BTreeSet::new();
    for version in ["1.0", "1.2"] {
        turtle_files(&root().join(version), &mut names);
    }
    let files: HashMap<_, _> = names
        .iter()
        .map(|name| (name.as_str(), File::read(name)))
        .collect();
    let (mut passed, mut unexpected, mut waiting) = (0, Vec::new(), BTreeSet::new());
    for name in &names {
        let file = &files[name.as_str()];
        for [case, property, kind] in &file.triples {
            if *property != iri(TYPE) || *kind != iri(&format!("{SHT}Validate")) {
                continue;
            }
            let label = name.trim_end_matches(".ttl");
            let action = file.one(case, &format!("{MF}action")).unwrap();
            let graph = |part: &str| match file.one(action, &format!("{SHT}{part}")) {
                Some(Term::Iri(iri)) => &files[iri.as_str().strip_prefix(BASE).unwrap()],
                other => panic!("{label}: {other:?}"),
            };
            let (data, shapes) = (graph("dataGraph"), graph("shapesGraph"));
            let mut statements = ShapesGraph::default();
            for [s, p, o] in &shapes.triples {
                let Term::Iri(p) = p else { unreachable!() };
                statements.insert(s.clone(), p.clone(), o.clone()).unwrap();
            }
            let expected = expected(file, file.one(case, &format!("{MF}result")).unwrap());
            let read = Shapes::read(&statements);
            if std::ptr::eq(data, shapes) {
                let separate = match &read {
                    Ok(shapes) => Some(found(data, shapes).await),
                    Err(_) => None,
                };
                assert_eq!(found_with_own_shapes(data).await, separate, "{label}");
            }
            let outcome = match read {
                Ok(shapes) => {
                    let found = found(data, &shapes).await;
                    if Some(&found) == expected.as_ref() {
                        Ok(())
                    } else {
                        Err(format!("{label}: found {found:#?}, not {expected:#?}"))
                    }
                }
                Err(error) => Err(format!("{label}: {error}")),
            };
            match outcome {
                Ok(()) if later.contains_key(label) => {
                    unexpected.push(format!("{label} is in later.txt and passes"));
                }
                Ok(()) => passed += 1,
                Err(_) if later.contains_key(label) => _ = waiting.insert(label.to_owned()),
                Err(error) => unexpected.push(error),
            }
        }
    }
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
    let known: BTreeSet<_> = later.keys().map(|label| (*label).to_owned()).collect();
    assert_eq!(waiting, known, "later.txt names cases that do not exist");
    println!("{passed} cases pass, and {} wait", waiting.len());
}
