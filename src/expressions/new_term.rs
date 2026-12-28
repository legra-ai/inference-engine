//! New blank nodes and UUIDs.
use super::{
    function::NewTerm,
    term_value::{Make, TermValue},
};
use iri_rfc3987::Iri;
use rdf_structural_model::{BlankNodeId, LiteralFacets, Subject, Term};
use std::borrow::Cow;

/// The scope of the blank nodes in every term that the engine reads or makes.
pub(crate) const BLANK_NODE_SCOPE: &str = "urn:inference-engine:terms";

/// What a new term belongs to, besides the values of a solution.
pub(super) struct Owner<'a> {
    pub scope: &'a Scope,
    pub rule: usize,
    pub place: usize,
}
/// Where rules run.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scope {
    /// The name of the graph, and nothing for the default graph.
    pub graph: String,
    /// A random number of the run. No other run may make the same UUIDs.
    pub run: u128,
    /// The time that the run has for `NOW()`.
    pub now: Option<Term>,
}
/// Numbers for what makes new terms in one rule.
#[derive(Debug, Default)]
pub(crate) struct Places {
    next: usize,
    /// The number of the solutions that expressions are for now, if one of them has asked.
    solution: Option<usize>,
}
impl Places {
    /// A place of its own.
    pub fn place(&mut self) -> usize {
        self.next += 1;
        self.next - 1
    }
    /// The place of all expressions for the same solutions.
    pub fn solution(&mut self) -> usize {
        let known = self.solution;
        let place = known.unwrap_or_else(|| self.place());
        self.solution = Some(place);
        place
    }
    /// What comes next is for other solutions, also if they have the same values.
    pub const fn other_solutions(&mut self) {
        self.solution = None;
    }
    /// What comes next is for the solutions that had this number.
    #[cfg(feature = "engine")]
    pub const fn same_solutions(&mut self, solution: usize) {
        self.solution = Some(solution);
    }
    /// Leave some numbers out. What comes next is for other solutions.
    pub const fn skip(&mut self, count: usize) {
        self.next += count;
        self.other_solutions();
    }
}
impl Owner<'_> {
    /// The term for a solution. A variable without a value is a part of it like the others.
    pub fn term(&self, kind: NewTerm, solution: &[Option<Cow<'_, Term>>]) -> Option<Term> {
        match kind {
            NewTerm::BlankNode => self.blank_node(solution),
            NewTerm::Uuid => {
                let iri = format!("urn:uuid:{}", self.uuid(solution));
                Some(Term::Iri(Iri::parse(iri.as_str()).ok()?.into()))
            }
            NewTerm::UuidText => Some(Make::text(self.uuid(solution))),
            NewTerm::BlankNodeFor => {
                let (text, solution) = solution.split_last()?;
                let mut name = self.name(solution);
                name.add("text", text.as_ref()?.plain_text()?);
                self.labelled(&name)
            }
        }
    }
    /// A UUID of version 8, whose bits the maker chooses.
    fn uuid(&self, solution: &[Option<Cow<'_, Term>>]) -> String {
        const VERSION: u128 = 8 << 76;
        const VARIANT: u128 = 2 << 62;
        const FIXED: u128 = (0xf << 76) | (3 << 62);
        let mut name = self.name(solution);
        name.add("run", &self.scope.run.to_string());
        name.add("rule", &self.rule.to_string());
        name.add("place", &self.place.to_string());
        let mut bytes = [0; 16];
        bytes.copy_from_slice(&name.0.finalize().as_bytes()[..16]);
        let number = (u128::from_be_bytes(bytes) & !FIXED) | VERSION | VARIANT;
        let digits = format!("{number:032x}");
        let parts = [0..8, 8..12, 12..16, 16..20, 20..32].map(|part| &digits[part]);
        parts.join("-")
    }
    fn name(&self, solution: &[Option<Cow<'_, Term>>]) -> Name {
        let mut name = Name::default();
        name.add("graph", &self.scope.graph);
        for value in solution {
            match value {
                Some(value) => name.add_term(value),
                None => name.add("nothing", ""),
            }
        }
        name
    }
    /// The blank node for one solution.
    ///
    /// Its label is made from everything that it belongs to. So each triple of a head gets
    /// the same node, and a rule that runs again for the same solution makes no other one.
    /// No label of an input starts in this way.
    fn blank_node(&self, solution: &[Option<Cow<'_, Term>>]) -> Option<Term> {
        self.labelled(&self.name(solution))
    }
    fn labelled(&self, name: &Name) -> Option<Term> {
        let hash = name.0.finalize().to_hex();
        let label = format!("rule{}_{}_{}", self.rule, self.place, &hash[..32]);
        let scope = Iri::parse(BLANK_NODE_SCOPE).ok()?;
        let node = BlankNodeId::try_new(scope.into(), label).ok()?;
        Some(Term::BlankNode(node))
    }
}
/// Everything that a term belongs to, written in one way only.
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
