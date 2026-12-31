use super::term::NODE_BYTES;
use super::{BlankNode, PredicatePattern, TermPattern, TriplePattern, TriplesItem, Variable};
use iri_rfc3987::Iri;

/// A property path.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Path {
    /// One predicate.
    Predicate(Iri<String>),
    /// `^path`: from object to subject.
    Inverse(Box<Path>),
    /// `first/second/...`: one after the other.
    Sequence(Vec<Path>),
    /// `first|second|...`: any of them.
    Alternative(Vec<Path>),
    /// `path*`, `path+` or `path?`.
    Repeated(Box<Path>, Repetition),
    /// `!(first|^second|...)`: one predicate that is not among these.
    Negated(NegatedSet),
}

/// How often a path is repeated.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Repetition {
    /// `*`
    ZeroOrMore,
    /// `+`
    OneOrMore,
    /// `?`
    ZeroOrOne,
}
impl Repetition {
    /// Whether a node leads to itself without any step.
    #[must_use]
    pub const fn has_zero(self) -> bool {
        !matches!(self, Self::OneOrMore)
    }
    /// Whether there can be more than one step.
    #[must_use]
    pub const fn has_many(self) -> bool {
        !matches!(self, Self::ZeroOrOne)
    }
}

/// The predicates that a step must not have.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub struct NegatedSet {
    /// Those of a step from subject to object. `None` if there is no such step.
    // bounded: written out in one text, as the other one.
    pub forwards: Option<Vec<Iri<String>>>,
    /// Those of a step from object to subject.
    pub backwards: Option<Vec<Iri<String>>>,
}
impl NegatedSet {
    fn iris(&self) -> impl Iterator<Item = &Iri<String>> {
        let both = [&self.forwards, &self.backwards].into_iter();
        both.flatten().flatten()
    }
}

/// Two terms with a path between them.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct PathPattern {
    /// Where the path starts.
    pub subject: TermPattern,
    /// How it goes.
    pub path: Path,
    /// Where it ends.
    pub object: TermPattern,
}
impl PathPattern {
    /// Patterns that say the same, of which those that are still paths have no sequence around
    /// them. `fresh` supplies the blank nodes between the steps; it has to return another one
    /// each time.
    ///
    /// Sequences of sequences are split as well. The table in SPARQL 1.2, 18.3.2.5, does not say so
    /// itself, but its examples do (issue 226 there).
    #[must_use]
    pub fn expand(self, fresh: &mut impl FnMut() -> BlankNode) -> Vec<TriplesItem> {
        // bounded: one pattern per part that the text has in the path.
        let mut items = Vec::new();
        self.path
            .expand(self.subject, self.object, false, fresh, &mut items);
        items
    }
    /// The terms at both ends.
    #[must_use]
    pub const fn ends(&self) -> [&TermPattern; 2] {
        [&self.subject, &self.object]
    }
    /// Visit the variables at its ends.
    pub fn visit_variables<'a>(&'a self, visitor: &mut impl FnMut(&'a Variable)) {
        for end in self.ends() {
            if let TermPattern::Variable(variable) = end {
                visitor(variable);
            }
        }
    }
    /// Visit the blank nodes at its ends.
    pub fn visit_blank_nodes<'a>(&'a self, visitor: &mut impl FnMut(&'a BlankNode)) {
        for end in self.ends() {
            if let TermPattern::BlankNode(node) = end {
                visitor(node);
            }
        }
    }
    /// Replace the blank nodes at its ends.
    #[cfg(feature = "engine")]
    pub fn rename_blank_nodes(&mut self, rename: &mut impl FnMut(&mut BlankNode)) {
        for end in [&mut self.subject, &mut self.object] {
            if let TermPattern::BlankNode(node) = end {
                rename(node);
            }
        }
    }
}
impl Path {
    /// How much memory a copy needs, roughly.
    pub(super) fn bytes(&self) -> usize {
        NODE_BYTES
            + match self {
                Self::Predicate(iri) => iri.as_str().len(),
                Self::Inverse(path) | Self::Repeated(path, _) => path.bytes(),
                Self::Sequence(parts) | Self::Alternative(parts) => {
                    parts.iter().map(Self::bytes).sum()
                }
                Self::Negated(set) => set.iris().map(|iri| NODE_BYTES + iri.as_str().len()).sum(),
            }
    }
    /// Visit every property that it names.
    #[cfg(feature = "engine")]
    pub(crate) fn visit_properties<'a>(&'a self, visitor: &mut impl FnMut(&'a Iri<String>)) {
        match self {
            Self::Predicate(iri) => visitor(iri),
            Self::Inverse(path) | Self::Repeated(path, _) => path.visit_properties(visitor),
            Self::Sequence(parts) | Self::Alternative(parts) => {
                for part in parts {
                    part.visit_properties(visitor);
                }
            }
            Self::Negated(set) => set.iris().for_each(visitor),
        }
    }
    /// From where it ends to where it starts. A repeated path stays one.
    #[cfg(feature = "engine")]
    pub(crate) fn inverse(self) -> Self {
        match self {
            Self::Inverse(path) => *path,
            Self::Repeated(path, repetition) => {
                Self::Repeated(Box::new(path.inverse()), repetition)
            }
            path => Self::Inverse(Box::new(path)),
        }
    }
    /// Whether it can lead somewhere without a step.
    pub(crate) fn can_be_empty(&self) -> bool {
        match self {
            Self::Predicate(_) | Self::Negated(_) => false,
            Self::Inverse(path) => path.can_be_empty(),
            Self::Sequence(parts) => parts.iter().all(Self::can_be_empty),
            Self::Alternative(parts) => parts.iter().any(Self::can_be_empty),
            Self::Repeated(path, repetition) => repetition.has_zero() || path.can_be_empty(),
        }
    }
    /// Whether it does so from a term that is no node, if a query names that (SPARQL 1.2, 18.5).
    /// In a sequence there is a variable between two steps, which only stands for nodes.
    pub(crate) fn names_itself(&self) -> bool {
        match self {
            Self::Predicate(_) | Self::Negated(_) => false,
            Self::Inverse(path) => path.names_itself(),
            Self::Sequence(parts) => matches!(&parts[..], [part] if part.names_itself()),
            Self::Alternative(parts) => parts.iter().any(Self::names_itself),
            Self::Repeated(path, repetition) => repetition.has_zero() || path.names_itself(),
        }
    }
    fn expand(
        self,
        subject: TermPattern,
        object: TermPattern,
        is_inverse: bool,
        fresh: &mut dyn FnMut() -> BlankNode,
        items: &mut Vec<TriplesItem>,
    ) {
        let [from, to] = match is_inverse {
            true => [object.clone(), subject.clone()],
            false => [subject.clone(), object.clone()],
        };
        match self {
            Self::Predicate(iri) => items.push(TriplesItem::Triple(TriplePattern {
                subject: from,
                predicate: PredicatePattern::Iri(iri),
                object: to,
            })),
            Self::Inverse(path) => {
                let mut hidden = || fresh().hidden();
                let fresh: &mut dyn FnMut() -> BlankNode = &mut hidden;
                path.expand(subject, object, !is_inverse, fresh, items);
            }
            Self::Sequence(mut steps) => {
                // The steps stand in the order of the text, also if it goes backwards.
                let Some(last) = steps.pop() else {
                    return;
                };
                let mut from = from;
                for step in steps {
                    let next = TermPattern::BlankNode(fresh());
                    step.expand(from, next.clone(), false, fresh, items);
                    from = next;
                }
                last.expand(from, to, false, fresh, items);
            }
            path => items.push(TriplesItem::Path(PathPattern {
                subject: from,
                path,
                object: to,
            })),
        }
    }
}
