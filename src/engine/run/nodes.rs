//! The blank nodes of the caller and of the engine.
use crate::engine::rdf::BlankLabels;
use iri_rfc3987::Iri;
use rdf_structural_model::{BlankNodeId, Subject, Term, Triple};
use std::{
    collections::HashMap,
    io,
    sync::{Mutex, MutexGuard, PoisonError},
};

/// Keeps the scopes of blank nodes, which the dictionary has as numbers.
///
/// Two nodes are the same if they have the same scope and label. Nodes that the engine makes
/// have a scope of their own.
pub(super) struct Nodes {
    own: Iri<String>,
    scopes: Mutex<Scopes>,
}
#[derive(Default)]
struct Scopes {
    // bounded: the sources of blank nodes that the caller tells apart.
    all: Vec<Iri<String>>,
    // bounded: as `all`.
    numbers: HashMap<Box<str>, usize>,
}
impl Nodes {
    pub fn new(own: Iri<String>) -> Self {
        Self {
            own,
            scopes: Mutex::default(),
        }
    }
    fn scopes(&self) -> MutexGuard<'_, Scopes> {
        self.scopes.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// How the dictionary names the nodes of a scope. `None` for the scope of the engine.
    pub fn labels(&self, scope: Iri<&str>) -> Option<BlankLabels> {
        if scope.as_str() == self.own.as_str() {
            return None;
        }
        let mut scopes = self.scopes();
        if let Some(number) = scopes.numbers.get(scope.as_str()) {
            return Some(BlankLabels::Input(*number));
        }
        let number = scopes.all.len();
        scopes.numbers.insert(scope.as_str().into(), number);
        scopes.all.push(scope.into());
        Some(BlankLabels::Input(number))
    }
    /// A term of the dictionary as the caller knows it.
    pub fn outgoing(&self, term: Term) -> io::Result<Term> {
        Ok(match term {
            Term::BlankNode(node) => Term::BlankNode(self.node(&node)?),
            Term::Triple(triple) => {
                let subject = match triple.subject() {
                    Subject::BlankNode(node) => Subject::BlankNode(self.node(node)?),
                    subject => subject.clone(),
                };
                let object = self.outgoing(triple.object().clone())?;
                Term::triple(Triple::new(subject, triple.predicate().clone(), object))
            }
            term => term,
        })
    }
    fn node(&self, node: &BlankNodeId) -> io::Result<BlankNodeId> {
        let label = node.label();
        let node = match BlankLabels::input_of(label) {
            Some((number, label)) => {
                let scopes = self.scopes();
                let scope = scopes.all.get(number);
                let scope = scope.ok_or_else(|| io::Error::other("unknown scope"))?;
                BlankNodeId::try_new(scope.clone(), label.to_owned())
            }
            None => BlankNodeId::try_new(self.own.clone(), label.to_owned()),
        };
        node.map_err(io::Error::other)
    }
}
