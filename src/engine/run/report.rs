//! Findings as statements: a SHACL validation report.
use super::finding::{Finding, FindingDetails};
use crate::shacl::{PathNode, PathStatements, Verdict};
use iri_rfc3987::Iri;
use rdf_structural_model::{BlankNodeId, GraphName, Literal, Quad, Subject, Term, Triple};
use std::io;

macro_rules! sh {
    ($name:literal) => {
        concat!("http://www.w3.org/ns/shacl#", $name)
    };
}
const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";
/// The graph with the problem, as in the report of the command.
const SOURCE: &str = "http://purl.org/dc/terms/source";
/// What the check says about itself. It is another kind of `sh:AbstractResult`.
const NOTE_CLASS: &str = "https://ekgf.org/ontology/data-quality#Note";
const NOTE: &str = "https://ekgf.org/ontology/data-quality#note";

/// Makes the statements of one report, finding by finding.
pub(super) struct Report {
    graph: GraphName,
    /// The scope of the engine's own blank nodes.
    scope: Iri<String>,
    /// Results and notes together.
    results: u64,
}
impl Report {
    pub const fn new(graph: GraphName, scope: Iri<String>) -> Self {
        Self {
            graph,
            scope,
            results: 0,
        }
    }
    /// No other node that the engine makes has a label that starts like these.
    fn node(&self, label: &str) -> io::Result<BlankNodeId> {
        BlankNodeId::try_new(self.scope.clone(), label.to_owned()).map_err(io::Error::other)
    }
    fn path_node(&self, result: u64, place: usize) -> io::Result<BlankNodeId> {
        self.node(&format!("report_result{result}_path{place}"))
    }
    fn iri(iri: &str) -> io::Result<Iri<String>> {
        Ok(Iri::parse(iri).map_err(io::Error::other)?.into())
    }
    /// What the report says about one node.
    fn about(&self, node: &BlankNodeId, statements: Vec<(&str, Term)>) -> io::Result<Vec<Quad>> {
        let quad = |(property, value)| {
            let subject = Subject::BlankNode(node.clone());
            let triple = Triple::new(subject, Self::iri(property)?, value);
            Ok(Quad::new(triple, self.graph.clone()))
        };
        // bounded: by the parts of one finding.
        statements.into_iter().map(quad).collect()
    }
    /// The statements for one more result, or for a note about the check.
    pub fn add(&mut self, finding: &Finding) -> io::Result<Vec<Quad>> {
        let messages = match &finding.details {
            FindingDetails::Shape(details) => details.messages.clone(),
            _ => vec![Literal::string(finding.message.clone())],
        };
        self.entry(finding, finding.result_severity(), messages)
    }
    /// The statements that note how often SHACL counts a result, if the report has it less often.
    pub fn repeated(&mut self, finding: &Finding, message: String) -> io::Result<Vec<Quad>> {
        self.entry(finding, None, vec![Literal::string(message)])
    }
    /// A result, or a note if there is no severity.
    fn entry(
        &mut self,
        finding: &Finding,
        severity: Option<shacl_structural_model::Severity>,
        messages: Vec<Literal>,
    ) -> io::Result<Vec<Quad>> {
        let iri = |iri| Self::iri(iri).map(Term::Iri);
        let (class, link) = match severity {
            Some(_) => (sh!("ValidationResult"), sh!("result")),
            None => (NOTE_CLASS, NOTE),
        };
        let result = self.node(&format!("report_result{}", self.results))?;
        self.results += 1;
        let mut about = vec![
            (TYPE, iri(class)?),
            (sh!("focusNode"), finding.focus.clone()),
            (sh!("sourceConstraintComponent"), iri(finding.kind.iri())?),
        ];
        let path = finding.path.as_ref().map(PathStatements::of);
        let number = self.results - 1;
        let term = |node: &PathNode| match node {
            PathNode::Iri(iri) => Ok(Term::Iri(iri.clone())),
            PathNode::Known(known) => iri(known),
            PathNode::Blank(place) => Ok(Term::BlankNode(self.path_node(number, *place)?)),
        };
        let mut statements = Vec::new();
        for (node, property, value) in path.iter().flat_map(|path| &path.statements) {
            let about = vec![(*property, term(value)?)];
            statements.extend(self.about(&self.path_node(number, *node)?, about)?);
        }
        let path = path.map(|path| term(&path.path)).transpose()?;
        let graph = match finding.graph.clone() {
            GraphName::Default => None,
            GraphName::Iri(iri) => Some(Term::Iri(iri)),
            GraphName::BlankNode(node) => Some(Term::BlankNode(node)),
            GraphName::Extension(never) => match never {},
        };
        let constraint = match &finding.details {
            FindingDetails::Shape(details) => details.constraint.clone(),
            _ => finding.contradicts.clone(),
        };
        for (property, value) in [
            (sh!("resultPath"), path),
            (sh!("value"), finding.value.clone()),
            (sh!("sourceConstraint"), constraint),
            (SOURCE, graph),
        ] {
            about.extend(value.map(|value| (property, value)));
        }
        if let Some(severity) = severity {
            about.push((sh!("resultSeverity"), iri(severity.as_iri())?));
        }
        let message = |message| (sh!("resultMessage"), Term::Literal(message));
        if let FindingDetails::Shape(details) = &finding.details {
            about.push((sh!("sourceShape"), details.shape.clone()));
        }
        about.extend(messages.into_iter().map(message));
        statements.extend(self.about(&result, about)?);
        let link = vec![(link, Term::BlankNode(result))];
        statements.extend(self.about(&self.node("report")?, link)?);
        Ok(statements)
    }
    /// The statements about the report, once it has all results. One that has not all of them
    /// does not say whether the data conforms.
    pub fn end(&self, verdict: &Verdict, is_complete: bool) -> io::Result<Vec<Quad>> {
        let iri = |iri| Self::iri(iri).map(Term::Iri);
        let mut about = vec![(TYPE, iri(sh!("ValidationReport"))?)];
        for severity in verdict.stated() {
            about.push((sh!("conformanceDisallows"), iri(severity.as_iri())?));
        }
        if is_complete {
            let conforms = Literal::typed(verdict.conforms().to_string(), Self::iri(BOOLEAN)?);
            let conforms = conforms.map_err(io::Error::other)?;
            about.push((sh!("conforms"), Term::Literal(conforms)));
        }
        self.about(&self.node("report")?, about)
    }
}
