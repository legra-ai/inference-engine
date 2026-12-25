//! New blank nodes.
use iri_rfc3987::Iri;
use rdf_structural_model::{BlankNodeId, LiteralFacets, Subject, Term};
use std::borrow::Cow;

/// The scope of the blank nodes in every term that the engine reads or makes.
pub(crate) const BLANK_NODE_SCOPE: &str = "urn:inference-engine:terms";

/// What a new blank node belongs to, besides the values of a solution.
pub(super) struct Owner<'a> {
    /// The name of the graph in which the rule runs, and nothing for the default graph.
    pub graph: &'a str,
    pub rule: usize,
    pub place: usize,
}
impl Owner<'_> {
    /// The blank node for one solution.
    ///
    /// Its label is made from everything that it belongs to. So each triple of a head gets
    /// the same node, and a rule that runs again for the same solution makes no other one.
    /// No label of an input starts in this way.
    pub fn blank_node(&self, solution: &[Cow<'_, Term>]) -> Option<Term> {
        let mut name = Name::default();
        name.add("graph", self.graph);
        for value in solution {
            name.add_term(value);
        }
        let hash = name.0.finalize().to_hex();
        let label = format!("rule{}_{}_{}", self.rule, self.place, &hash[..32]);
        let scope = Iri::parse(BLANK_NODE_SCOPE).ok()?;
        let node = BlankNodeId::try_new(scope.into(), label).ok()?;
        Some(Term::BlankNode(node))
    }
}
/// Everything that a node belongs to, written in one way only.
#[derive(Default)]
struct Name(blake3::Hasher);
impl Name {
    /// The kind keeps an IRI and a text with the same characters apart, and the length two
    /// texts that follow each other.
    fn add(&mut self, kind: &str, text: &str) {
        for part in [kind, text] {
            self.0.update(&(part.len() as u64).to_le_bytes());
            self.0.update(part.as_bytes());
        }
    }
    /// At most as deep as a triple term can be.
    fn add_term(&mut self, term: &Term) {
        match term {
            Term::Iri(iri) => self.add("iri", iri.as_str()),
            Term::BlankNode(node) => self.add("node", node.label()),
            Term::Literal(literal) => {
                self.add("literal", literal.lexical());
                self.add("datatype", literal.metadata().datatype().as_str());
                match literal.metadata().facets() {
                    LiteralFacets::None => {}
                    LiteralFacets::Language(language) => self.add("language", language.as_str()),
                    LiteralFacets::Directional {
                        language,
                        direction,
                    } => {
                        self.add("language", language.as_str());
                        self.add("direction", direction.as_str());
                    }
                }
            }
            Term::Triple(triple) => {
                self.add("triple", "");
                match triple.subject() {
                    Subject::Iri(iri) => self.add("iri", iri.as_str()),
                    Subject::BlankNode(node) => self.add("node", node.label()),
                    Subject::Extension(never) => match *never {},
                }
                self.add("iri", triple.predicate().as_str());
                self.add_term(triple.object());
            }
            Term::Extension(never) => match *never {},
        }
    }
}
