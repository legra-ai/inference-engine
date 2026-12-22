use super::acyclic::Acyclic;
use crate::sparql_rl::CheckError;
use crate::sparql_syntax::{BlankNode, PredicatePattern, TermPattern, TriplePattern, Variable};
use rdf_structural_model::Literal;
use std::collections::{HashMap, HashSet};
use std::ptr;

/// The limit on comparisons is used up.
#[derive(Clone, Copy, Debug)]
pub(super) struct TooManyComparisons {
    limit: usize,
}
impl From<TooManyComparisons> for CheckError {
    fn from(TooManyComparisons { limit }: TooManyComparisons) -> Self {
        Self::TooManyComparisons { limit }
    }
}

/// Counts comparisons, so that no rule set takes for ever.
pub(super) struct Work {
    remaining: usize,
    limit: usize,
}
impl Work {
    pub const fn new(limit: usize) -> Self {
        Self {
            remaining: limit,
            limit,
        }
    }
    pub const fn charge(&mut self) -> Result<(), TooManyComparisons> {
        match self.remaining.checked_sub(1) {
            Some(remaining) => {
                self.remaining = remaining;
                Ok(())
            }
            None => Err(TooManyComparisons { limit: self.limit }),
        }
    }
}

/// Where a term stands. Both sides can use the same name for different variables.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Side {
    /// In a pattern of a body, where a blank node is a variable.
    Pattern,
    /// In a template of a head, where a blank node is a new one each time.
    Template,
}
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Name<'a> {
    Variable(&'a Variable),
    BlankNode(&'a BlankNode),
}
#[derive(Clone, Copy, Debug)]
pub(super) enum Node<'a> {
    Open(Side, Name<'a>),
    Iri(&'a str),
    Literal(&'a Literal),
    /// A blank node that a template makes, which equals nothing else.
    New(&'a BlankNode),
    Triple(Side, &'a TriplePattern),
}
impl<'a> Node<'a> {
    pub fn term(side: Side, term: &'a TermPattern) -> Self {
        match term {
            TermPattern::Variable(variable) => Self::Open(side, Name::Variable(variable)),
            TermPattern::Iri(iri) => Self::Iri(iri.as_str()),
            TermPattern::Literal(literal) => Self::Literal(literal),
            TermPattern::BlankNode(node) if side == Side::Template => Self::New(node),
            TermPattern::BlankNode(node) => Self::Open(side, Name::BlankNode(node)),
            TermPattern::Triple(triple) => Self::Triple(side, triple),
        }
    }
    fn predicate(side: Side, predicate: &'a PredicatePattern) -> Self {
        match predicate {
            PredicatePattern::Variable(variable) => Self::Open(side, Name::Variable(variable)),
            PredicatePattern::Iri(iri) => Self::Iri(iri.as_str()),
        }
    }
}

/// Whether a template can generate a triple that a pattern matches: whether there are
/// values for the variables of both that make them the same triple.
pub(super) struct Overlap<'a, 'w> {
    // bounded: variables of one pattern and one template.
    bindings: HashMap<(Side, Name<'a>), Node<'a>>,
    work: &'w mut Work,
}
impl<'a, 'w> Overlap<'a, 'w> {
    pub fn exists(
        pattern: &'a TriplePattern,
        template: &'a TriplePattern,
        work: &'w mut Work,
    ) -> Result<bool, TooManyComparisons> {
        let mut overlap = Self {
            bindings: HashMap::new(),
            work,
        };
        Ok(overlap.unify(pattern, template)?
            && overlap.has_iris_as_predicates(Side::Pattern, pattern)?
            && overlap.has_iris_as_predicates(Side::Template, template)?
            && Acyclic::check(&mut overlap, pattern)?)
    }
    /// Give the variables values that make both triples equal.
    fn unify(
        &mut self,
        pattern: &'a TriplePattern,
        template: &'a TriplePattern,
    ) -> Result<bool, TooManyComparisons> {
        // Values stay as they are, so each pair of triples has to be compared once.
        // bounded: pairs of triple terms, by the limit on comparisons.
        let mut compared = HashSet::new();
        let mut pending = vec![(
            Node::Triple(Side::Pattern, pattern),
            Node::Triple(Side::Template, template),
        )];
        while let Some((left, right)) = pending.pop() {
            self.work.charge()?;
            let (left, right) = (self.resolve(left)?, self.resolve(right)?);
            match (left, right) {
                (Node::Open(side, name), Node::Open(other_side, other))
                    if (side, name) == (other_side, other) => {}
                (Node::Open(side, name), value) | (value, Node::Open(side, name)) => {
                    self.bindings.insert((side, name), value);
                }
                (Node::Iri(left), Node::Iri(right)) if left == right => {}
                (Node::Literal(left), Node::Literal(right)) if left == right => {}
                (Node::New(left), Node::New(right)) if left == right => {}
                (Node::Triple(side, left), Node::Triple(other_side, right)) => {
                    if compared.insert((ptr::from_ref(left), ptr::from_ref(right))) {
                        let parts = Self::parts(side, left).into_iter();
                        pending.extend(parts.zip(Self::parts(other_side, right)));
                    }
                }
                _ => return Ok(false),
            }
        }
        Ok(true)
    }
    fn parts(side: Side, triple: &'a TriplePattern) -> [Node<'a>; 3] {
        [
            Node::term(side, &triple.subject),
            Node::predicate(side, &triple.predicate),
            Node::term(side, &triple.object),
        ]
    }
    /// The value of a variable as far as it is known.
    pub fn resolve(&mut self, mut node: Node<'a>) -> Result<Node<'a>, TooManyComparisons> {
        while let Node::Open(side, name) = node {
            let Some(value) = self.bindings.get(&(side, name)) else {
                break;
            };
            node = *value;
            self.work.charge()?;
        }
        Ok(node)
    }
    fn has_iris_as_predicates(
        &mut self,
        side: Side,
        triple: &'a TriplePattern,
    ) -> Result<bool, TooManyComparisons> {
        // bounded: triple terms of one pattern or template.
        let mut predicates = Vec::new();
        triple.visit_triples(&mut |triple| predicates.push(&triple.predicate));
        for predicate in predicates {
            let value = self.resolve(Node::predicate(side, predicate))?;
            if !matches!(value, Node::Iri(_) | Node::Open(..)) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
