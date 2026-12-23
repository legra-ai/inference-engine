//! One authored graph, written with short names.
use super::super::source_support::Fixture;
use super::{Triple, close, matches};
use inference_engine::{
    entailment::{Rdfs12ClosureOutcome, Rdfs12ClosureReport},
    reasoning::{LiteralRuleSelection, Rdf12SourceDiagnostic as D},
};
use iri_rfc3987::Iri;
use rdf_reasoning::{RdfSelectedDatatype as N, XsdDatatype as Xd};
use rdf_structural_model::Literal;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

pub struct Case {
    pub f: Fixture,
    pub selected: LiteralRuleSelection,
}
impl Case {
    pub fn new(selected: &[Xd]) -> Self {
        Self {
            f: Fixture::new(),
            selected: selected
                .iter()
                .map(|d| N::Xsd(*d))
                .fold(LiteralRuleSelection::default(), LiteralRuleSelection::with),
        }
    }
    /// `rdf:`, `rdfs:` and `xsd:` names, or an ordinary name.
    pub fn iri(&mut self, name: &str) -> u64 {
        let iri = match name.split_once(':') {
            Some(("rdf", local)) => format!("{RDF}{local}"),
            Some(("rdfs", local)) => format!("{RDFS}{local}"),
            Some(("owl", local)) => format!("http://www.w3.org/2002/07/owl#{local}"),
            Some(("xsd", local)) => format!("{XSD}{local}"),
            _ => format!("urn:rc:{name}"),
        };
        self.f.iri(&iri)
    }
    pub fn triple(&mut self, row: &str) -> Triple {
        let mut terms = row.split_whitespace().map(|name| self.iri(name));
        std::array::from_fn(|_| terms.next().unwrap())
    }
    pub fn assert(&mut self, rows: &[&str]) {
        for row in rows {
            let row = self.triple(row);
            self.f.store.inner.asserted.insert(row);
        }
    }
    pub fn typed(&mut self, lexical: &str, datatype: &str) -> u64 {
        let datatype = Iri::parse_owned(format!("{XSD}{datatype}")).unwrap();
        let literal = Literal::typed(lexical.to_owned(), datatype).unwrap();
        self.f.literal_metadata(lexical, literal.metadata().clone())
    }
    pub async fn close(&mut self) -> (Rdfs12ClosureOutcome, Vec<D<u64>>) {
        close(&mut self.f, self.selected).await.unwrap()
    }
    pub async fn closed(&mut self) -> Rdfs12ClosureReport {
        match self.close().await {
            (Rdfs12ClosureOutcome::Closed(report), diagnostics) if diagnostics.is_empty() => report,
            other => panic!("not closed: {other:?}"),
        }
    }
    /// The only diagnostic of an inconsistent graph.
    pub async fn conflict(&mut self) -> D<u64> {
        let (outcome, mut diagnostics) = self.close().await;
        assert!(matches!(outcome, Rdfs12ClosureOutcome::Inconsistent(_)));
        assert_eq!(diagnostics.len(), 1);
        diagnostics.pop().unwrap()
    }
    pub async fn holds(&mut self, target: &[Triple]) -> bool {
        let target = target.to_vec();
        matches(&mut self.f.store, &self.f.access, target, self.selected).await
    }
}
