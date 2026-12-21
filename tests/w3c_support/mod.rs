mod fixtures;
mod graph;
mod inherited;
mod rdfs;
use fixtures::Fixtures;
use graph::Terms;
use inference_engine::{
    entailment::{EntailmentLimits, SimpleEntailment},
    reasoning::LiteralRuleSelection,
};
pub use inherited::{run as run_inherited, run_closure as run_inherited_closure};
use oxrdf::{NamedNode, NamedOrBlankNode, Term, Triple};
use rdf_reasoning::{Rdf12Datatype, RdfSelectedDatatype};
use std::num::{NonZeroU32, NonZeroU64};

const MF: &str = "http://www.w3.org/2001/sw/DataAccess/tests/test-manifest#";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
fn named(value: &str) -> Term {
    NamedNode::new(value).unwrap().into()
}
fn object<'a>(triples: &'a [Triple], subject: &NamedOrBlankNode, predicate: &str) -> &'a Term {
    let mut values = triples
        .iter()
        .filter(|triple| &triple.subject == subject && triple.predicate.as_str() == predicate);
    let first = &values.next().expect("required manifest property").object;
    assert!(values.next().is_none(), "ambiguous manifest property");
    first
}
fn literal(term: &Term) -> &str {
    let Term::Literal(literal) = term else {
        panic!("expected manifest literal");
    };
    literal.value()
}

/// The manifest's extended datatype map, or `None` when it is outside the
/// selectable catalogue or contradicts the mandatory map.
fn selection(manifest: &[Triple], entry: &NamedOrBlankNode) -> Option<LiteralRuleSelection> {
    let datatypes = |property: &str| {
        let mut current = object(manifest, entry, &format!("{MF}{property}")).clone();
        let nil = named(&format!("{RDF}nil"));
        // bounded: manifest datatype lists are capped at 16 entries.
        let mut iris = Vec::new();
        while current != nil {
            assert!(iris.len() < 16, "bounded manifest datatype list exhausted");
            let node = NamedOrBlankNode::try_from(current).expect("datatype list node");
            let Term::NamedNode(iri) = object(manifest, &node, &format!("{RDF}first")) else {
                panic!("datatype list member must be an IRI");
            };
            iris.push(iri.as_str().to_owned());
            current = object(manifest, &node, &format!("{RDF}rest")).clone();
        }
        iris
    };
    let recognized = datatypes("recognizedDatatypes");
    let unrecognized = datatypes("unrecognizedDatatypes");
    if unrecognized
        .iter()
        .any(|iri| Rdf12Datatype::recognize_iri(iri).is_some() || recognized.contains(iri))
    {
        return None;
    }
    let mut selection = LiteralRuleSelection::default();
    for iri in &recognized {
        if Rdf12Datatype::recognize_iri(iri).is_some() {
            continue;
        }
        selection = selection.with(RdfSelectedDatatype::from_iri(iri)?);
    }
    Some(selection)
}

pub struct SuiteReport {
    pub passed: usize,
    pub unsupported_datatypes: Vec<String>,
    pub unsupported_decisions: Vec<String>,
}
pub async fn run_simple() -> SuiteReport {
    run_regime("simple").await
}
pub async fn run_rdfs() -> SuiteReport {
    run_regime("RDFS").await
}
pub async fn run_rdf() -> SuiteReport {
    run_regime("RDF").await
}
async fn run_regime(requested: &str) -> SuiteReport {
    let fixtures = Fixtures::open().await;
    let manifest = fixtures.parse("manifest.ttl").await;
    let manifest_type = named(&format!("{MF}Manifest"));
    let root = &manifest
        .iter()
        .find(|triple| {
            triple.predicate.as_str() == format!("{RDF}type") && triple.object == manifest_type
        })
        .expect("manifest root")
        .subject;
    let mut list = object(&manifest, root, &format!("{MF}entries")).clone();
    let nil = named(&format!("{RDF}nil"));
    let mut passed = 0;
    // bounded: the pinned manifest's entry list is capped at 128 before iteration.
    let mut unsupported_datatypes = Vec::new();
    // bounded: one undecided name per entry in the at-most-128-entry pinned manifest.
    let mut unsupported_decisions = Vec::new();
    let mut total = 0;
    while list != nil {
        assert!(total < 128, "bounded manifest entry list exhausted");
        total += 1;
        let subject = NamedOrBlankNode::try_from(list).expect("manifest list node");
        let entry =
            NamedOrBlankNode::try_from(object(&manifest, &subject, &format!("{RDF}first")).clone())
                .expect("manifest entry");
        list = object(&manifest, &subject, &format!("{RDF}rest")).clone();
        match literal(object(&manifest, &entry, &format!("{MF}entailmentRegime"))) {
            regime if regime == requested => {}
            "simple" | "RDF" | "RDFS" => continue,
            other => panic!("unclassified entailment regime: {other}"),
        }
        let name = literal(object(&manifest, &entry, &format!("{MF}name")));
        let Some(selected) = selection(&manifest, &entry) else {
            eprintln!("UNSUPPORTED W3C {requested}: {name} requests an unsupported datatype map");
            unsupported_datatypes.push(name.to_owned());
            continue;
        };
        if requested == "RDFS" && !selected.is_empty() {
            eprintln!("UNSUPPORTED W3C {requested}: {name} requests an RDFS extended map");
            unsupported_datatypes.push(name.to_owned());
            continue;
        }
        let kind = object(&manifest, &entry, &format!("{RDF}type"));
        let expected = if *kind == named(&format!("{MF}PositiveEntailmentTest")) {
            true
        } else {
            assert_eq!(*kind, named(&format!("{MF}NegativeEntailmentTest")));
            false
        };
        let input = fixtures
            .parse(fixtures.filename(object(&manifest, &entry, &format!("{MF}action"))))
            .await;
        let result = object(&manifest, &entry, &format!("{MF}result"));
        if requested == "RDF" {
            let target = match result {
                Term::Literal(value) if value.value() == "false" => rdfs::Target::Inconsistency,
                result => rdfs::Target::Graph(fixtures.parse(fixtures.filename(result)).await),
            };
            let inconsistency = matches!(target, rdfs::Target::Inconsistency);
            match rdfs::rdf_decide(input, target, selected).await {
                Ok(rdfs::Decision::Proved(observed)) if !inconsistency => {
                    assert_eq!(observed, expected, "W3C {requested}: {name}");
                    eprintln!("PASS W3C {requested}: {name}");
                    passed += 1;
                }
                Ok(rdfs::Decision::Inconsistent) => {
                    assert!(expected, "W3C {requested}: {name} is consistent");
                    eprintln!("PASS W3C {requested}: {name}");
                    passed += 1;
                }
                Ok(rdfs::Decision::Proved(_)) => {
                    assert!(!expected, "W3C {requested}: {name} must be inconsistent");
                    eprintln!("PASS W3C {requested}: {name}");
                    passed += 1;
                }
                Ok(rdfs::Decision::Unsupported) => {
                    eprintln!("UNSUPPORTED W3C {requested}: {name} has no complete decision");
                    unsupported_decisions.push(name.to_owned());
                }
                Err(error) => panic!("W3C {requested}: {name}: {error}"),
            }
            continue;
        }
        let target = fixtures.parse(fixtures.filename(result)).await;
        if !selected.is_empty() {
            match rdfs::simple_numeric_prove(input, target, selected).await {
                Ok(Some(observed)) => {
                    assert_eq!(observed, expected, "W3C {requested}: {name}");
                    eprintln!("PASS W3C {requested}: {name}");
                    passed += 1;
                }
                Ok(None) => {
                    eprintln!("UNSUPPORTED W3C {requested}: {name} has no datatype proof");
                    unsupported_decisions.push(name.to_owned());
                }
                Err(error) => panic!("W3C {requested}: {name}: {error}"),
            }
            continue;
        }
        if requested == "RDFS" {
            let closed =
                rdfs::closure_holds(input.clone(), rdfs::Target::Graph(target.clone()), selected)
                    .await;
            assert_eq!(closed, Ok(expected), "W3C {requested} closure: {name}");
            match rdfs::check(input, target).await {
                Ok(Some(observed)) => {
                    assert_eq!(observed, expected, "W3C {requested}: {name}");
                    eprintln!("PASS W3C {requested}: {name}");
                    passed += 1;
                }
                Ok(None) => {
                    eprintln!("UNSUPPORTED W3C {requested}: {name} has no complete decision");
                    unsupported_decisions.push(name.to_owned());
                }
                Err(error) => panic!("W3C {requested}: {name}: {error}"),
            }
            continue;
        }
        assert_eq!(requested, "simple", "unimplemented default-map regime");
        let mut terms = Terms::default();
        let source = terms.graph(input, 0);
        let target = terms.graph(target, 1);
        let limits = EntailmentLimits::new(
            NonZeroU32::new(1024).unwrap(),
            NonZeroU32::new(4096).unwrap(),
            NonZeroU32::new(1024).unwrap(),
            NonZeroU64::new(1_000_000).unwrap(),
        );
        let report = SimpleEntailment::new(limits)
            .check(&source, &target, &terms)
            .await
            .unwrap_or_else(|error| panic!("W3C {name}: {error}"));
        assert_eq!(report.entailed, expected, "W3C {name}");
        eprintln!("PASS W3C simple: {name}");
        passed += 1;
    }
    SuiteReport {
        passed,
        unsupported_datatypes,
        unsupported_decisions,
    }
}
