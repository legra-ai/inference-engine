//! Gives facts to the caller.
use super::{job::Output, nodes::Nodes};
use crate::engine::{
    delivery::{self, Delivery, DeliveryPart, Record},
    rdf::TermSyntax,
};
use iri_rfc3987::Iri;
use rdf_structural_model::{GraphName, Quad, Subject, Term, Triple};
use shacl_structural_model::ShaclPath;
use std::{io, pin::Pin, sync::Arc};
use tokio::sync::mpsc;

/// Reads terms of the dictionary as the caller knows them.
pub(super) struct Decoder {
    syntax: TermSyntax,
    nodes: Arc<Nodes>,
}
impl Decoder {
    pub fn new(nodes: Arc<Nodes>) -> Self {
        Self {
            syntax: TermSyntax::new(),
            nodes,
        }
    }
    pub fn term(&self, text: &str) -> io::Result<Term> {
        self.nodes.outgoing(self.syntax.owned(text)?)
    }
    /// A term that has the labels of the dictionary.
    pub fn named(&self, term: Term) -> io::Result<Term> {
        self.nodes.outgoing(term)
    }
    pub fn subject(&self, text: &str) -> io::Result<Subject> {
        self.term(text)?.try_into().map_err(io::Error::other)
    }
    pub fn iri(&self, text: &str) -> io::Result<Iri<String>> {
        match self.syntax.owned(text)? {
            Term::Iri(iri) => Ok(iri),
            _ => Err(io::Error::other("a predicate is an IRI")),
        }
    }
    pub fn path(&self, property: &str) -> io::Result<ShaclPath> {
        self.iri(property).map(ShaclPath::Predicate)
    }
    pub fn graph(&self, text: &str) -> io::Result<GraphName> {
        Ok(match self.subject(text)? {
            Subject::Iri(iri) => GraphName::Iri(iri),
            Subject::BlankNode(node) => GraphName::BlankNode(node),
            Subject::Extension(never) => match never {},
        })
    }
}

/// Sends facts to the task of the caller.
pub(super) struct Facts {
    pub nodes: Arc<Nodes>,
    pub output: mpsc::Sender<Output>,
}
impl Delivery for Facts {
    fn part(&self) -> Box<dyn DeliveryPart> {
        Box::new(Part {
            decoder: Decoder::new(self.nodes.clone()),
            output: self.output.clone(),
            facts: Vec::new(),
            bytes: 0,
            predicate: None,
            graph: None,
        })
    }
}
/// Facts of one task.
struct Part {
    decoder: Decoder,
    output: mpsc::Sender<Output>,
    // bounded: `BYTES`, and one fact.
    facts: Vec<Quad>,
    bytes: usize,
    /// Those of the fact before, which are often the same.
    predicate: Option<(String, Iri<String>)>,
    graph: Option<(String, GraphName)>,
}
impl Part {
    /// What the facts take that are sent together, about.
    const BYTES: usize = 256 * 1024;

    fn same<T: Clone>(
        known: &mut Option<(String, T)>,
        text: &str,
        read: impl FnOnce(&str) -> io::Result<T>,
    ) -> io::Result<T> {
        if let Some((_, value)) = known.as_ref().filter(|(known, _)| known == text) {
            return Ok(value.clone());
        }
        let value = read(text)?;
        *known = Some((text.to_owned(), value.clone()));
        Ok(value)
    }
}
impl DeliveryPart for Part {
    fn add(&mut self, record: Record<'_>) -> io::Result<()> {
        let decoder = &self.decoder;
        let delivery::Term { text, .. } = record.predicate;
        let predicate = Self::same(&mut self.predicate, text, |text| decoder.iri(text))?;
        let graph = match record.graph {
            Some(name) => Self::same(&mut self.graph, name.text, |text| decoder.graph(text))?,
            None => GraphName::Default,
        };
        let subject = decoder.subject(record.subject.text)?;
        let object = decoder.term(record.object.text)?;
        self.facts
            .push(Quad::new(Triple::new(subject, predicate, object), graph));
        let terms = [Some(record.subject), Some(record.object), record.graph];
        let texts = terms.into_iter().flatten().map(|term| term.text.len());
        self.bytes += size_of::<Quad>() + text.len() + texts.sum::<usize>();
        Ok(())
    }
    fn is_full(&self) -> bool {
        self.bytes >= Self::BYTES
    }
    fn pass_on(&mut self) -> Pin<Box<dyn Future<Output = io::Result<()>> + Send + '_>> {
        self.bytes = 0;
        let facts = std::mem::take(&mut self.facts);
        Box::pin(async move {
            if facts.is_empty() {
                return Ok(());
            }
            let sent = self.output.send(Output::Facts(facts)).await;
            sent.map_err(|_| io::Error::other("the caller has left"))
        })
    }
}
