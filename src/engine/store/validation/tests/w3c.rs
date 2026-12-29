//! The W3C test suites for SHACL Core and SHACL SPARQL, unmodified.
//!
//! `later.txt` names each case that needs a construct that the engine does not have.
use super::{Hierarchy, ShapeResults, Triple, load, try_validate_all};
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

fn root(suite: &str) -> PathBuf {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    fixtures.join(suite)
}
/// A file, with the names that its blank nodes have in all uses.
struct File {
    triples: Vec<Triple>,
}
impl File {
    fn read(root: &Path, name: &str) -> Self {
        let text = std::fs::read(root.join(name)).unwrap();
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
/// The focus node, path, value, component, severity, shape and constraint of a result.
type Row = [String; 7];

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
                "sourceConstraint",
            ]
            .map(|part| name(file.one(result, &format!("{SH}{part}"))))
        })
        .collect();
    rows.sort_unstable();
    Some(rows)
}
/// The messages that a case expects. Most cases have none.
fn expected_messages(file: &File, report: &Term) -> BTreeSet<String> {
    let results = file.all(report, &format!("{SH}result")).into_iter();
    let messages = results.flat_map(|result| file.all(result, &format!("{SH}resultMessage")));
    messages.map(super::text).collect()
}
/// `None` if a query says that there is no result.
async fn found(data: &File, shapes: &Shapes) -> Option<(Vec<Row>, BTreeSet<String>)> {
    let storage = load(Settings::default(), &[(None, &data.triples)]).await;
    let results = try_validate_all(&storage, shapes, Hierarchy::default()).await;
    Some(rows(results.ok()?).await)
}
/// The same for a graph that has its own shapes. `None` if they are refused.
async fn found_with_own_shapes(data: &File) -> Option<(Vec<Row>, BTreeSet<String>)> {
    let storage = load(Settings::default(), &[(None, &data.triples)]).await;
    let InputShapes { graph, hierarchy } = storage.input_shapes().await.unwrap();
    let shapes = Shapes::read(&graph)
        .inspect_err(|error| eprintln!("{error}"))
        .ok()?;
    let results = try_validate_all(&storage, &shapes, hierarchy).await;
    Some(rows(results.ok()?).await)
}
async fn rows(results: ShapeResults) -> (Vec<Row>, BTreeSet<String>) {
    let (mut rows, mut messages) = (Vec::new(), BTreeSet::new());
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
            node(result.source_constraint().unwrap().as_ref()),
        ];
        let said = result.messages().into_iter().map(Term::literal);
        messages.extend(said.map(|message| super::text(&message)));
        // The suites have a result as often as SHACL finds it.
        rows.extend((0..result.times()).map(|_| row.clone()));
    }
    rows.sort_unstable();
    (rows, messages)
}
fn turtle_files(root: &Path, folder: &Path, into: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            turtle_files(root, &path, into);
        } else if path.extension().is_some_and(|extension| extension == "ttl") {
            let name = path.strip_prefix(root).unwrap().to_str().unwrap();
            into.insert(name.replace('\\', "/"));
        }
    }
}

#[tokio::test]
async fn the_w3c_cases_for_core_have_the_expected_results() {
    check_suite("shacl-core").await;
}
#[tokio::test]
async fn the_w3c_cases_for_sparql_have_the_expected_results() {
    check_suite("shacl-sparql").await;
}
async fn check_suite(suite: &str) {
    let root = &root(suite);
    // Cases for SHACL 1.0 that SHACL 1.2 decides in another way.
    let changed = std::fs::read_to_string(root.join("changed.txt")).unwrap_or_default();
    let changed: BTreeSet<_> = changed.lines().collect();
    let later = std::fs::read_to_string(root.join("later.txt")).unwrap();
    // The case, and the slice and the construct that it waits for.
    let later: BTreeMap<_, _> = later
        .lines()
        .filter_map(|line| line.split_once(' '))
        .collect();
    let mut names = BTreeSet::new();
    for version in ["1.0", "1.2"] {
        turtle_files(root, &root.join(version), &mut names);
    }
    let files: HashMap<_, _> = names
        .iter()
        .map(|name| (name.as_str(), File::read(root, name)))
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
            let report = file.one(case, &format!("{MF}result")).unwrap();
            let expected = expected(file, report);
            let expected_messages = expected_messages(file, report);
            let read = Shapes::read(&statements);
            if std::ptr::eq(data, shapes) {
                let separate = match &read {
                    Ok(shapes) => found(data, shapes).await,
                    Err(error) => {
                        eprintln!("{label}: {error}");
                        None
                    }
                };
                let own = found_with_own_shapes(data).await;
                if own != separate {
                    unexpected.push(format!("{label}: own shapes {own:#?}, not {separate:#?}"));
                }
            }
            let outcome = match read {
                Ok(shapes) => match found(data, &shapes).await {
                    None if expected.is_none() => Ok(()),
                    None => Err(format!("{label}: a query says that it fails")),
                    Some((found, _)) if Some(&found) != expected.as_ref() => {
                        Err(format!("{label}: found {found:#?}, not {expected:#?}"))
                    }
                    Some((_, messages)) if !messages.is_superset(&expected_messages) => Err(
                        format!("{label}: found {messages:#?}, not {expected_messages:#?}"),
                    ),
                    Some(_) => Ok(()),
                },
                // A construct of a later slice is no failure in the sense of a case.
                Err(error) if expected.is_none() && !later.contains_key(label) => {
                    println!("{label}: {error}");
                    Ok(())
                }
                Err(error) => Err(format!("{label}: {error}")),
            };
            let outcome = match (changed.contains(label), outcome) {
                (true, Ok(())) => Err(format!("{label} is in changed.txt and passes")),
                (true, Err(_)) => Ok(()),
                (false, outcome) => outcome,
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
