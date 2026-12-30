//! Reads the documents of a question.
use super::conformance_support::Document;
use inference_engine::shacl::ShapesGraph;
use iri_rfc3987::Iri;
use rdf_structural_model::{GraphName, Quad, Subject, Term};
use shacl_conformance::conformance_core::{
    judge::{Answer, ProductErrorKind},
    product::{Input, Question},
};

/// The data, and the shapes or rules.
pub struct Documents {
    // bounded: a test case.
    data: Vec<Quad>,
    /// None if the data is the same document, so that its blank nodes are the same too.
    shapes: Option<Vec<Quad>>,
    /// What the shapes import.
    imported: Vec<Quad>,
}
impl Documents {
    pub async fn read(question: &Question, data: &Input, shapes: &Input) -> Result<Self, Answer> {
        // The first one is the shapes.
        let mut imported = Vec::new();
        for (number, import) in question.sources().into_iter().enumerate().skip(1) {
            imported.extend(Document::statements(import, number + 1).await?);
        }
        Ok(Self {
            data: Document::statements(data, 0).await?,
            shapes: match data.is_same(shapes) {
                true => None,
                false => Some(Document::statements(shapes, 1).await?),
            },
            imported,
        })
    }
    /// The shapes with all that they import.
    pub fn shapes(&self) -> Result<ShapesGraph, Answer> {
        let mut graph = ShapesGraph::default();
        let shapes = self.shapes.as_ref().unwrap_or(&self.data);
        for statement in shapes.iter().chain(&self.imported) {
            let triple = statement.triple();
            let subject = match triple.subject() {
                Subject::Iri(iri) => Term::Iri(iri.clone()),
                Subject::BlankNode(node) => Term::BlankNode(node.clone()),
                Subject::Extension(never) => match *never {},
            };
            let object = triple.object().clone();
            let inserted = graph.insert(subject, triple.predicate().clone(), object);
            inserted.map_err(|error| Answer::error(ProductErrorKind::Limit, error.to_string()))?;
        }
        Ok(graph)
    }
    /// The documents of the question in the graphs where the runner looks for them, without
    /// imports.
    pub fn named(&self) -> Result<Vec<Quad>, Answer> {
        let mut named = Vec::new();
        for (graph, statements) in [
            ("urn:conformance:data", Some(&self.data)),
            ("urn:conformance:shapes", self.shapes.as_ref()),
        ] {
            let graph = Iri::parse(graph).map(Iri::from);
            let graph = graph
                .map_err(|error| Answer::error(ProductErrorKind::Internal, error.to_string()))?;
            named.extend(statements.into_iter().flatten().map(|statement| {
                Quad::new(statement.triple().clone(), GraphName::Iri(graph.clone()))
            }));
        }
        Ok(named)
    }
    pub fn data(&self) -> &[Quad] {
        &self.data
    }
    /// Whether the shapes are in the data, with nothing to import.
    pub const fn is_one(&self) -> bool {
        self.shapes.is_none() && self.imported.is_empty()
    }
}
