//! Applicable inherited cases, measured with RDF 1.2's mandatory default map.
use super::{MF, RDF, fixtures::Fixtures, graph::Terms, literal, named, object, rdfs};
use inference_engine::entailment::{EntailmentLimits, SimpleEntailment};
use oxrdf::{NamedOrBlankNode, Term, Triple};
use rdf_reasoning::{Rdf12Datatype, RdfXmlLiteralRuleId};
use serde::{Deserialize, Serialize};
use std::num::{NonZeroU32, NonZeroU64};
use xsd_datatypes::XsdNumericDatatype;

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
/// Explicitly requested optional value operations beyond the mandatory map.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Selection {
    pub numeric: Vec<XsdNumericDatatype>,
    pub xml_literal: bool,
}
impl Request {
    const NUMERIC: [XsdNumericDatatype; 5] = [
        XsdNumericDatatype::Integer,
        XsdNumericDatatype::Decimal,
        XsdNumericDatatype::Float,
        XsdNumericDatatype::Double,
        XsdNumericDatatype::Int,
    ];
    fn numeric_selection(&self) -> Option<Selection> {
        if self.recognized.iter().any(|iri| {
            Rdf12Datatype::recognize_iri(iri).is_none()
                && !Self::NUMERIC.iter().any(|d| d.iri() == iri)
                && RdfXmlLiteralRuleId::from_datatype_iri(iri).is_none()
        }) || self
            .unrecognized
            .iter()
            .any(|iri| Rdf12Datatype::recognize_iri(iri).is_some() || self.recognized.contains(iri))
        {
            return None;
        }
        // bounded: the five implemented numeric operations, independent of graph size.
        let numeric: Vec<_> = Self::NUMERIC
            .into_iter()
            .filter(|d| self.recognized.iter().any(|iri| iri == d.iri()))
            .collect();
        let xml_literal = self
            .recognized
            .iter()
            .any(|iri| RdfXmlLiteralRuleId::from_datatype_iri(iri).is_some());
        (!numeric.is_empty() || xml_literal).then_some(Selection {
            numeric,
            xml_literal,
        })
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

pub async fn run() -> Report {
    let fixtures = Fixtures::inherited().await;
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
    let entries = list(
        &manifest,
        object(&manifest, root, &format!("{MF}entries")).clone(),
    );
    assert_eq!(entries.len(), 48);
    // bounded: exactly one result per the 48 active, pinned main-manifest entries.
    let mut report = Report {
        cases: Vec::with_capacity(48),
    };
    for entry in entries {
        let entry = NamedOrBlankNode::try_from(entry).expect("manifest entry");
        let kind = object(&manifest, &entry, &format!("{RDF}type"));
        let expected = if *kind == named(&format!("{MF}PositiveEntailmentTest")) {
            true
        } else {
            assert_eq!(*kind, named(&format!("{MF}NegativeEntailmentTest")));
            false
        };
        let request = Request {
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
            query: query(&fixtures, object(&manifest, &entry, &format!("{MF}result"))),
        };
        // Execution cannot inspect the case name, approval label or expected answer.
        let result = execute(&fixtures, &request).await.grade(expected);
        report.cases.push(ResultRow {
            name: literal(object(&manifest, &entry, &format!("{MF}name"))).to_owned(),
            regime: request.regime,
            approval: iri(object(
                &manifest,
                &entry,
                "http://www.w3.org/ns/rdftest#approval",
            ))
            .to_owned(),
            query: request.query.kind(),
            recognized: request.recognized,
            unrecognized: request.unrecognized,
            expected,
            result,
        });
    }
    report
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
            &selected,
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
    // bounded: original syntax fixtures have at most 1024 rows per file; copies
    // retain the capped parser input for a second, independently scoped procedure.
    let mut terms = Terms::default();
    let source = terms.graph(input.clone(), 0);
    let goal = terms.graph(target.clone(), 1);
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
        // A simple proof remains a proof in RDF; absence alone is inconclusive there.
        Ok(result) if result.entailed || matches!(regime, Regime::Simple) => {
            Observation::Decided(result.entailed)
        }
        Ok(_) => match rdfs::refute(input, target).await {
            // Every RDFS interpretation is an RDF interpretation for the same map.
            // Only a completed countermodel transfers; an RDFS positive proof does not.
            Ok(true) => Observation::Decided(false),
            Ok(false) => Observation::Unsupported(Reason::Regime),
            Err(error) => Observation::Error(error),
        },
        Err(error) => Observation::Error(error.to_string()),
    }
}

#[cfg(test)]
mod tests;
