use iri_rfc3987::Iri;
use rdf_structural_model::Literal;
use serde::Serialize;
use std::fmt;

/// A variable. `?x` and `$x` are the same one.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct Variable(String);
impl Variable {
    pub(crate) const fn new(name: String) -> Self {
        Self(name)
    }
    /// How the name starts for the predicate of a step in a path. No text can have such a name.
    pub(crate) const STEP: &str = "predicate ";
    /// A variable for the predicate of a step in a path.
    #[cfg(feature = "engine")]
    pub(crate) fn for_step(number: usize) -> Self {
        Self(format!("{}{number}", Self::STEP))
    }
    /// The name without its mark.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.0
    }
}
impl fmt::Display for Variable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "?{}", self.0)
    }
}

/// The name that a text gives to a blank node.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct BlankNodeLabel(String);
impl BlankNodeLabel {
    pub(crate) const fn new(label: String) -> Self {
        Self(label)
    }
    /// The label without `_:`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A blank node of one text.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub enum BlankNode {
    /// Written as `_:label`.
    Labelled(BlankNodeLabel),
    /// Without a name in the text, from `[ ]`, a collection, a reifier or a path.
    /// The number is different for each one in a text.
    Anonymous(usize),
    /// Between two steps of a path with `^` around them, which gives only its ends away
    /// (SPARQL 1.2, 18.5). The numbers are those of `Anonymous`.
    Hidden(usize),
}
impl BlankNode {
    /// The same one, where solutions do not have it.
    pub(super) fn hidden(self) -> Self {
        match self {
            Self::Anonymous(number) => Self::Hidden(number),
            node => node,
        }
    }
}
impl fmt::Display for BlankNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Labelled(label) => write!(f, "_:{}", label.as_str()),
            Self::Anonymous(_) | Self::Hidden(_) => f.write_str("[]"),
        }
    }
}

/// What one node of the tree needs besides its text, roughly.
pub(super) const NODE_BYTES: usize = 64;

/// An RDF term, or a pattern or template for one.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum TermPattern {
    /// A variable. Data has none.
    Variable(Variable),
    /// An IRI.
    Iri(Iri<String>),
    /// A literal, as written.
    Literal(Literal),
    /// A blank node.
    BlankNode(BlankNode),
    /// A triple term, possibly with variables in it.
    Triple(Box<TriplePattern>),
}
impl TermPattern {
    /// How much memory a copy needs, roughly.
    pub(super) fn bytes(&self) -> usize {
        NODE_BYTES
            + match self {
                Self::Variable(variable) => variable.0.len(),
                Self::Iri(iri) => iri.as_str().len(),
                Self::Literal(literal) => {
                    literal.lexical().len() + literal.metadata().datatype().as_str().len()
                }
                Self::BlankNode(BlankNode::Labelled(label)) => label.0.len(),
                Self::BlankNode(BlankNode::Anonymous(_) | BlankNode::Hidden(_)) => 0,
                Self::Triple(triple) => triple.bytes(),
            }
    }
    /// Visit this term and those in the subjects and objects inside it.
    pub fn visit<'a>(&'a self, visitor: &mut impl FnMut(&'a Self)) {
        visitor(self);
        if let Self::Triple(triple) = self {
            triple.subject.visit(visitor);
            triple.object.visit(visitor);
        }
    }
}
impl From<PredicatePattern> for TermPattern {
    fn from(predicate: PredicatePattern) -> Self {
        match predicate {
            PredicatePattern::Variable(variable) => Self::Variable(variable),
            PredicatePattern::Iri(iri) => Self::Iri(iri),
        }
    }
}

/// What can be a predicate.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum PredicatePattern {
    /// A variable. Data has none.
    Variable(Variable),
    /// An IRI.
    Iri(Iri<String>),
}

impl PredicatePattern {
    fn bytes(&self) -> usize {
        match self {
            Self::Variable(variable) => variable.0.len(),
            Self::Iri(iri) => iri.as_str().len(),
        }
    }
}

/// A triple, or a pattern or template for one. As in the grammar, the subject can be
/// any term.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct TriplePattern {
    /// First position.
    pub subject: TermPattern,
    /// Second position.
    pub predicate: PredicatePattern,
    /// Third position.
    pub object: TermPattern,
}
impl TriplePattern {
    pub(super) fn bytes(&self) -> usize {
        self.subject.bytes() + self.predicate.bytes() + self.object.bytes()
    }
    /// Visit every variable, as often as it occurs.
    pub fn visit_variables<'a>(&'a self, visitor: &mut impl FnMut(&'a Variable)) {
        self.visit_triples(&mut |triple| {
            // The parts that are triples themselves get their own visit.
            if let TermPattern::Variable(variable) = &triple.subject {
                visitor(variable);
            }
            if let PredicatePattern::Variable(variable) = &triple.predicate {
                visitor(variable);
            }
            if let TermPattern::Variable(variable) = &triple.object {
                visitor(variable);
            }
        });
    }
    /// Visit every blank node, as often as it occurs.
    pub fn visit_blank_nodes<'a>(&'a self, visitor: &mut impl FnMut(&'a BlankNode)) {
        for term in [&self.subject, &self.object] {
            term.visit(&mut |term| {
                if let TermPattern::BlankNode(node) = term {
                    visitor(node);
                }
            });
        }
    }
    /// Replace blank nodes, as often as they occur.
    pub fn rename_blank_nodes(&mut self, rename: &mut impl FnMut(&mut BlankNode)) {
        for term in [&mut self.subject, &mut self.object] {
            match term {
                TermPattern::BlankNode(node) => rename(node),
                // At most as deep as the parser allows terms to be.
                TermPattern::Triple(triple) => triple.rename_blank_nodes(rename),
                TermPattern::Variable(_) | TermPattern::Iri(_) | TermPattern::Literal(_) => {}
            }
        }
    }
    /// Visit this triple and all triple terms in it.
    pub fn visit_triples<'a>(&'a self, visitor: &mut impl FnMut(&'a Self)) {
        visitor(self);
        for term in [&self.subject, &self.object] {
            term.visit(&mut |term| {
                if let TermPattern::Triple(triple) = term {
                    visitor(triple);
                }
            });
        }
    }
}
