//! Applicable inherited cases, measured with RDF 1.2's mandatory default map.
use super::{MF, RDF, fixtures::Fixtures, graph::Terms, literal, named, object, rdfs};
use inference_engine::entailment::{EntailmentLimits, SimpleEntailment};
use inference_engine::reasoning::LiteralRuleSelection;
use oxrdf::{NamedOrBlankNode, Term, Triple};
use rdf_reasoning::{Rdf12Datatype, RdfSelectedDatatype};
use serde::{Deserialize, Serialize};
use std::num::{NonZeroU32, NonZeroU64};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
enum Regime {
    #[serde(rename = "simple")]
    Simple,
    #[serde(rename = "RDF")]
    Rdf,
    #[serde(rename = "RDFS")]
    Rdfs,
}
impl Regime {
    fn parse(value: &str) -> Self {
        match value {
            "simple" => Self::Simple,
            "RDF" => Self::Rdf,
            "RDFS" => Self::Rdfs,
            other => panic!("unclassified inherited regime: {other}"),
        }
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum QueryKind {
    Graph,
    Inconsistency,
}
enum Query {
    Graph(String),
    Inconsistency,
}
impl Query {
    fn kind(&self) -> QueryKind {
        match self {
            Self::Graph(_) => QueryKind::Graph,
            Self::Inconsistency => QueryKind::Inconsistency,
        }
    }
}
struct Request {
    regime: Regime,
    recognized: Vec<String>,
    unrecognized: Vec<String>,
    input: String,
    query: Query,
}
impl Request {
    /// The explicitly requested optional datatypes beyond the mandatory map, if
    /// every recognized IRI is mandatory or selectable and none is also unrecognized.
    fn numeric_selection(&self) -> Option<LiteralRuleSelection> {
        if self.recognized.iter().any(|iri| {
            Rdf12Datatype::recognize_iri(iri).is_none()
                && RdfSelectedDatatype::from_iri(iri).is_none()
        }) || self
            .unrecognized
            .iter()
            .any(|iri| Rdf12Datatype::recognize_iri(iri).is_some() || self.recognized.contains(iri))
        {
            return None;
        }
        let selection = self
            .recognized
            .iter()
            .filter_map(|iri| RdfSelectedDatatype::from_iri(iri))
            .fold(LiteralRuleSelection::default(), LiteralRuleSelection::with);
        (!selection.is_empty()).then_some(selection)
    }
    fn default_map(&self) -> bool {
        self.recognized
            .iter()
            .all(|iri| Rdf12Datatype::recognize_iri(iri).is_some())
            && self
                .unrecognized
                .iter()
                .all(|iri| Rdf12Datatype::recognize_iri(iri).is_none())
    }
}
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Reason {
    DatatypeMap,
    Regime,
    CompleteDecision,
    CompleteConsistency,
    SourceConflictPolicy,
}
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "kebab-case", deny_unknown_fields)]
enum Status {
    Pass { observed: bool },
    Fail { expected: bool, observed: bool },
    Unsupported { reason: Reason },
    Error { message: String },
}
enum Observation {
    Decided(bool),
    Unsupported(Reason),
    Error(String),
}
impl Observation {
    fn grade(self, expected: bool) -> Status {
        match self {
            Self::Decided(observed) if observed == expected => Status::Pass { observed },
            Self::Decided(observed) => Status::Fail { expected, observed },
            Self::Unsupported(reason) => Status::Unsupported { reason },
            Self::Error(message) => Status::Error { message },
        }
    }
}
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct ResultRow {
    name: String,
    regime: Regime,
    approval: String,
    query: QueryKind,
    recognized: Vec<String>,
    unrecognized: Vec<String>,
    expected: bool,
    result: Status,
}
#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    cases: Vec<ResultRow>,
}

impl Report {
    pub fn rdf_positive_proofs(&self) -> usize {
        self.cases
            .iter()
            .filter(|r| {
                matches!(r.regime, Regime::Rdf)
                    && matches!(r.result, Status::Pass { observed: true })
            })
            .count()
    }
    pub fn total(&self) -> usize {
        self.cases.len()
    }
    pub fn passed(&self) -> usize {
        self.cases
            .iter()
            .filter(|r| matches!(r.result, Status::Pass { .. }))
            .count()
    }
    pub fn failed(&self) -> usize {
        self.cases
            .iter()
            .filter(|r| matches!(r.result, Status::Fail { .. }))
            .count()
    }
    pub fn errors(&self) -> usize {
        self.cases
            .iter()
            .filter(|r| matches!(r.result, Status::Error { .. }))
            .count()
    }
    pub fn unsupported(&self) -> usize {
        self.cases
            .iter()
            .filter(|r| matches!(r.result, Status::Unsupported { .. }))
            .count()
    }
}

fn list(manifest: &[Triple], mut current: Term) -> Vec<Term> {
    // bounded: manifest lists have at most 128 entries; cycles hit this hard limit.
    let mut values = Vec::new();
    while current != named(&format!("{RDF}nil")) {
        assert!(values.len() < 128, "manifest list cap");
        let node = NamedOrBlankNode::try_from(current).expect("list node");
        values.push(object(manifest, &node, &format!("{RDF}first")).clone());
        current = object(manifest, &node, &format!("{RDF}rest")).clone();
    }
    values
}
fn iri(term: &Term) -> &str {
    let Term::NamedNode(iri) = term else {
        panic!("required manifest IRI")
    };
    iri.as_str()
}
fn datatypes(manifest: &[Triple], entry: &NamedOrBlankNode, property: &str) -> Vec<String> {
    let values = list(
        manifest,
        object(manifest, entry, &format!("{MF}{property}")).clone(),
    );
    assert!(values.len() <= 16, "bounded datatype requests");
    // bounded: at most sixteen pinned datatype IRIs, each at most 4096 bytes.
    values
        .iter()
        .map(|v| {
            let text = iri(v);
            assert!(text.len() <= 4096);
            text.to_owned()
        })
        .collect()
}
fn query(fixtures: &Fixtures, value: &Term) -> Query {
    if let Term::Literal(value) = value {
        assert_eq!(
            value.datatype().as_str(),
            "http://www.w3.org/2001/XMLSchema#boolean"
        );
        assert!(matches!(value.value(), "false" | "0"));
        Query::Inconsistency
    } else {
        Query::Graph(fixtures.filename(value).to_owned())
    }
}

/// One manifest entry; execution sees only its request.
struct Entry {
    name: String,
    approval: String,
    expected: bool,
    request: Request,
}

async fn entries(fixtures: &Fixtures) -> Vec<Entry> {
    fixtures.verify_all().await;
    let manifest = fixtures.parse("manifest.ttl").await;
    let root = &manifest
        .iter()
        .find(|t| {
            t.predicate.as_str() == format!("{RDF}type")
                && t.object == named(&format!("{MF}Manifest"))
        })
        .expect("manifest root")
        .subject;
    let nodes = list(
        &manifest,
        object(&manifest, root, &format!("{MF}entries")).clone(),
    );
    assert_eq!(nodes.len(), 48);
    // bounded: the 48 active, pinned main-manifest entries.
    let mut entries = Vec::with_capacity(48);
    for entry in nodes {
        let entry = NamedOrBlankNode::try_from(entry).expect("manifest entry");
        let kind = object(&manifest, &entry, &format!("{RDF}type"));
        let expected = if *kind == named(&format!("{MF}PositiveEntailmentTest")) {
            true
        } else {
            assert_eq!(*kind, named(&format!("{MF}NegativeEntailmentTest")));
            false
        };
        let approval = object(&manifest, &entry, "http://www.w3.org/ns/rdftest#approval");
        entries.push(Entry {
            name: literal(object(&manifest, &entry, &format!("{MF}name"))).to_owned(),
            approval: iri(approval).to_owned(),
            expected,
            request: Request {
                regime: Regime::parse(literal(object(
                    &manifest,
                    &entry,
                    &format!("{MF}entailmentRegime"),
                ))),
                recognized: datatypes(&manifest, &entry, "recognizedDatatypes"),
                unrecognized: datatypes(&manifest, &entry, "unrecognizedDatatypes"),
                input: fixtures
                    .filename(object(&manifest, &entry, &format!("{MF}action")))
                    .to_owned(),
                query: query(fixtures, object(&manifest, &entry, &format!("{MF}result"))),
            },
        });
    }
    entries
}

pub async fn run() -> Report {
    let fixtures = Fixtures::inherited().await;
    // bounded: exactly one result per pinned entry.
    let mut report = Report {
        cases: Vec::with_capacity(48),
    };
    for entry in entries(&fixtures).await {
        // Execution cannot inspect the case name, approval label or expected answer.
        let result = execute(&fixtures, &entry.request)
            .await
            .grade(entry.expected);
        report.cases.push(ResultRow {
            name: entry.name,
            regime: entry.request.regime,
            approval: entry.approval,
            query: entry.request.query.kind(),
            recognized: entry.request.recognized,
            unrecognized: entry.request.unrecognized,
            expected: entry.expected,
            result,
        });
    }
    report
}

/// Decide by materializing the RDFS closure and matching: every RDFS entry, and
/// each positive entry of a weaker regime, which RDFS entails too. Returns the
/// names of the entries that got the expected verdict and of those that did not.
pub async fn run_closure() -> [Vec<String>; 2] {
    let fixtures = Fixtures::inherited().await;
    let [mut agreed, mut differed] = [Vec::new(), Vec::new()];
    for entry in entries(&fixtures).await {
        let request = &entry.request;
        if request.regime != Regime::Rdfs && !entry.expected {
            continue;
        }
        let selected = match request.numeric_selection() {
            Some(selected) => selected,
            None if request.default_map() => LiteralRuleSelection::default(),
            None => panic!("{}: unsupported datatype map", entry.name),
        };
        let target = match &request.query {
            Query::Graph(path) => rdfs::Target::Graph(fixtures.parse(path).await),
            Query::Inconsistency => rdfs::Target::Inconsistency,
        };
        let input = fixtures.parse(&request.input).await;
        let holds = rdfs::closure_holds(input, target, selected)
            .await
            .unwrap_or_else(|error| panic!("{}: {error}", entry.name));
        if holds == entry.expected {
            agreed.push(entry.name);
        } else {
            differed.push(entry.name);
        }
    }
    [agreed, differed]
}

async fn execute(fixtures: &Fixtures, request: &Request) -> Observation {
    if !request.default_map() {
        let Some(selected) = request.numeric_selection() else {
            return Observation::Unsupported(Reason::DatatypeMap);
        };
        if !matches!(request.regime, Regime::Rdf | Regime::Rdfs) {
            return Observation::Unsupported(Reason::Regime);
        }
        let target = match &request.query {
            Query::Graph(path) => rdfs::Target::Graph(fixtures.parse(path).await),
            Query::Inconsistency => rdfs::Target::Inconsistency,
        };
        return match rdfs::numeric_decide(
            fixtures.parse(&request.input).await,
            target,
            selected,
            request.regime == Regime::Rdfs,
        )
        .await
        {
            Ok(rdfs::Decision::Proved(value)) => Observation::Decided(value),
            Ok(rdfs::Decision::Inconsistent) if matches!(request.query, Query::Inconsistency) => {
                Observation::Decided(true)
            }
            Ok(rdfs::Decision::Inconsistent) => {
                Observation::Unsupported(Reason::SourceConflictPolicy)
            }
            Ok(rdfs::Decision::Unsupported) => Observation::Unsupported(match request.query {
                Query::Inconsistency => Reason::CompleteConsistency,
                Query::Graph(_) => Reason::CompleteDecision,
            }),
            Err(error) => Observation::Error(error),
        };
    }
    if !matches!(request.regime, Regime::Rdfs) && matches!(request.query, Query::Inconsistency) {
        return Observation::Unsupported(Reason::CompleteConsistency);
    }
    let input = fixtures.parse(&request.input).await;
    let target = match &request.query {
        Query::Graph(path) => rdfs::Target::Graph(fixtures.parse(path).await),
        Query::Inconsistency => rdfs::Target::Inconsistency,
    };
    if matches!(request.regime, Regime::Simple | Regime::Rdf) {
        let rdfs::Target::Graph(target) = target else {
            unreachable!("guarded consistency query")
        };
        return graph_decision(request.regime, input, target).await;
    }
    match rdfs::decide(input, target).await {
        Ok(rdfs::Decision::Proved(value)) => Observation::Decided(value),
        Ok(rdfs::Decision::Inconsistent) if matches!(request.query, Query::Inconsistency) => {
            Observation::Decided(true)
        }
        Ok(rdfs::Decision::Inconsistent) => Observation::Unsupported(Reason::SourceConflictPolicy),
        Ok(rdfs::Decision::Unsupported) => Observation::Unsupported(match request.query {
            Query::Inconsistency => Reason::CompleteConsistency,
            Query::Graph(_) => Reason::CompleteDecision,
        }),
        Err(error) => Observation::Error(error),
    }
}

async fn graph_decision(regime: Regime, input: Vec<Triple>, target: Vec<Triple>) -> Observation {
    if regime == Regime::Rdf {
        return match rdfs::rdf_decide(
            input,
            rdfs::Target::Graph(target),
            LiteralRuleSelection::default(),
        )
        .await
        {
            Ok(rdfs::Decision::Proved(value)) => Observation::Decided(value),
            Ok(rdfs::Decision::Inconsistent) => {
                Observation::Unsupported(Reason::SourceConflictPolicy)
            }
            Ok(rdfs::Decision::Unsupported) => Observation::Unsupported(Reason::Regime),
            Err(error) => Observation::Error(error),
        };
    }
    let mut terms = Terms::default();
    let source = terms.graph(input, 0);
    let goal = terms.graph(target, 1);
    let limits = EntailmentLimits::new(
        NonZeroU32::new(1024).unwrap(),
        NonZeroU32::new(4096).unwrap(),
        NonZeroU32::new(1024).unwrap(),
        NonZeroU64::new(1_000_000).unwrap(),
    );
    match SimpleEntailment::new(limits)
        .check(&source, &goal, &terms)
        .await
    {
        Ok(result) => Observation::Decided(result.entailed),
        Err(error) => Observation::Error(error.to_string()),
    }
}

#[cfg(test)]
mod tests;
