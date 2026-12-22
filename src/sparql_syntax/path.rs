use super::term::NODE_BYTES;
use super::{BlankNode, PredicatePattern, TermPattern, TriplePattern};
use iri_rfc3987::Iri;

/// A property path of fixed length.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Path {
    /// One predicate.
    Predicate(Iri<String>),
    /// `^path`: from object to subject.
    Inverse(Box<Path>),
    /// `first/second/...`: one after the other.
    Sequence(Vec<Path>),
}

/// Two terms with a path between them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PathPattern {
    /// Where the path starts.
    pub subject: TermPattern,
    /// How it goes.
    pub path: Path,
    /// Where it ends.
    pub object: TermPattern,
}
impl PathPattern {
    /// The triple patterns that say the same. `fresh` supplies the blank nodes
    /// between the steps; it has to return another one each time.
    #[must_use]
    pub fn expand(self, fresh: &mut impl FnMut() -> BlankNode) -> Vec<TriplePattern> {
        // bounded: one pattern per predicate that the text names in the path.
        let mut triples = Vec::new();
        self.path
            .expand(self.subject, self.object, fresh, &mut triples);
        triples
    }
}
impl Path {
    /// How much memory a copy needs, roughly.
    pub(super) fn bytes(&self) -> usize {
        NODE_BYTES
            + match self {
                Self::Predicate(iri) => iri.as_str().len(),
                Self::Inverse(path) => path.bytes(),
                Self::Sequence(steps) => steps.iter().map(Self::bytes).sum(),
            }
    }
    fn expand(
        self,
        subject: TermPattern,
        object: TermPattern,
        fresh: &mut impl FnMut() -> BlankNode,
        triples: &mut Vec<TriplePattern>,
    ) {
        match self {
            Self::Predicate(iri) => triples.push(TriplePattern {
                subject,
                predicate: PredicatePattern::Iri(iri),
                object,
            }),
            Self::Inverse(path) => path.expand(object, subject, fresh, triples),
            Self::Sequence(mut steps) => {
                let Some(last) = steps.pop() else {
                    return;
                };
                let mut from = subject;
                for step in steps {
                    let to = TermPattern::BlankNode(fresh());
                    step.expand(from, to.clone(), fresh, triples);
                    from = to;
                }
                last.expand(from, object, fresh, triples);
            }
        }
    }
}
