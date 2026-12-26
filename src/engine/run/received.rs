//! Takes the statements of the caller into the store.
use super::{error::RefusedStatement, nodes::Nodes};
use crate::engine::{
    Limit,
    rdf::BlankLabels,
    store::{Batch, BoxedError, EncodedTerm, TermLimits},
};
use rdf_structural_model::{BlankNodeId, GraphName, Quad, Subject, Term, Triple};
use std::{io, num::NonZeroU32};

/// Encodes statements for the dictionary.
pub(super) struct Encoder<'a> {
    pub nodes: &'a Nodes,
    pub limits: TermLimits,
    /// How deep triple terms may nest.
    pub depth: NonZeroU32,
}
impl Encoder<'_> {
    pub fn state(&self, quad: &Quad, batch: &mut Batch) -> Result<(), BoxedError> {
        let triple = quad.triple();
        let subject = self.subject(triple.subject())?;
        let predicate = EncodedTerm::of_iri(triple.predicate().borrow(), self.limits.text)?;
        let object = self.object(triple.object())?;
        let row = [
            batch.encoded(&subject)?,
            batch.encoded(&predicate)?,
            batch.encoded(&object)?,
        ];
        let graph = match quad.graph() {
            GraphName::Default => None,
            GraphName::Iri(iri) => Some(EncodedTerm::of_iri(iri.borrow(), self.limits.text)?),
            GraphName::BlankNode(node) => Some(self.subject(&Subject::BlankNode(node.clone()))?),
            GraphName::Extension(never) => match *never {},
        };
        let graph = graph.map(|name| batch.encoded(&name)).transpose()?;
        batch.state(row, graph);
        Ok(())
    }
    fn labels(&self, node: &BlankNodeId) -> Result<BlankLabels, RefusedStatement> {
        if !BlankLabels::can_write(node.label()) {
            let label = node.label().to_owned();
            return Err(RefusedStatement::BlankNodeLabel(label));
        }
        let labels = self.nodes.labels(node.scope().borrow());
        labels.ok_or_else(|| RefusedStatement::OwnScope(node.scope().as_str().to_owned()))
    }
    fn subject(&self, subject: &Subject) -> Result<EncodedTerm, BoxedError> {
        let labels = match subject {
            Subject::BlankNode(node) => self.labels(node)?,
            _ => BlankLabels::Kept,
        };
        let subject = Self::borrowed_subject(subject);
        let term = EncodedTerm::of_subject(&subject, labels, self.limits.text)?;
        Ok(term)
    }
    fn object(&self, object: &Term) -> Result<EncodedTerm, BoxedError> {
        let labels = match object {
            Term::BlankNode(node) => self.labels(node)?,
            Term::Triple(_) => return self.triple(object),
            _ => BlankLabels::Kept,
        };
        Ok(EncodedTerm::new(
            &Self::borrowed(object),
            labels,
            self.limits,
        )?)
    }
    /// A triple term. Its nodes can have several scopes, so each gets its label first.
    fn triple(&self, object: &Term) -> Result<EncodedTerm, BoxedError> {
        let mut depth = 0;
        let mut inner = object;
        while let Term::Triple(triple) = inner {
            depth += 1;
            inner = triple.object();
        }
        if depth > self.depth.get() {
            return Err(io::Error::from(Limit::Depth).into());
        }
        let named = self.named(object)?;
        let term = Self::borrowed(&named);
        Ok(EncodedTerm::new(&term, BlankLabels::Kept, self.limits)?)
    }
    /// The same term, with the labels of the dictionary.
    pub fn named(&self, term: &Term) -> Result<Term, BoxedError> {
        Ok(match term {
            Term::BlankNode(node) => Term::BlankNode(self.renamed(node)?),
            Term::Triple(triple) => {
                let subject = match triple.subject() {
                    Subject::BlankNode(node) => Subject::BlankNode(self.renamed(node)?),
                    subject => subject.clone(),
                };
                let object = self.named(triple.object())?;
                Term::triple(Triple::new(subject, triple.predicate().clone(), object))
            }
            term => term.clone(),
        })
    }
    fn renamed(&self, node: &BlankNodeId) -> Result<BlankNodeId, BoxedError> {
        let label = self.labels(node)?.label(node.label());
        Ok(BlankNodeId::try_new(node.scope().clone(), label)?)
    }
    fn borrowed_subject(subject: &Subject) -> Subject<&str> {
        match subject {
            Subject::Iri(iri) => Subject::Iri(iri.borrow()),
            Subject::BlankNode(node) => Subject::BlankNode(node.as_ref()),
            Subject::Extension(never) => match *never {},
        }
    }
    fn borrowed(term: &Term) -> Term<&str> {
        match term {
            Term::Iri(iri) => Term::Iri(iri.borrow()),
            Term::BlankNode(node) => Term::BlankNode(node.as_ref()),
            Term::Literal(literal) => Term::Literal(literal.as_ref()),
            Term::Triple(triple) => Term::triple(Triple::new(
                Self::borrowed_subject(triple.subject()),
                triple.predicate().borrow(),
                Self::borrowed(triple.object()),
            )),
            Term::Extension(never) => match *never {},
        }
    }
}
