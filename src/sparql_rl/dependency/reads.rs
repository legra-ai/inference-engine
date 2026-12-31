//! The patterns of a rule that match what other rules conclude.
use super::graph::DependencyKind;
use crate::sparql_rl::{Element, MatchedGraph, Rule, RuleElement};
use crate::sparql_syntax::{Path, PredicatePattern, TermPattern, TriplePattern, Variable};
use iri_rfc3987::Iri;
use std::borrow::Cow;

/// A pattern, and whether its rule has to wait for all triples that match.
pub(super) type Read<'a> = (Cow<'a, TriplePattern>, DependencyKind);

/// The patterns that a sequence of elements reads.
pub(super) struct Reads<'a> {
    // bounded: `RuleLimits::body_elements`, and the properties in the paths.
    found: Vec<Read<'a>>,
    kind: DependencyKind,
}
impl<'a> Reads<'a> {
    pub fn of(rule: &'a Rule) -> Vec<Read<'a>> {
        let outside = if rule.runs_once() {
            DependencyKind::Closed
        } else {
            DependencyKind::Open
        };
        let mut reads = Self::new(outside);
        reads.elements(&rule.body, rule.graph);
        reads.found
    }
    const fn new(kind: DependencyKind) -> Self {
        Self {
            found: Vec::new(),
            kind,
        }
    }
    fn elements(&mut self, elements: &'a [RuleElement], graph: MatchedGraph) {
        for part in elements {
            match &part.element {
                Element::Target(target) => self.pattern(&target.pattern, MatchedGraph::Everything),
                Element::Triple(pattern) => self.pattern(pattern, graph),
                Element::Path(path) if graph == MatchedGraph::Everything => {
                    if path.needs_nodes() {
                        self.any(None);
                    }
                    self.path(&path.pattern.path);
                }
                Element::Path(_)
                | Element::Filter(_)
                | Element::Conforming(_)
                | Element::Set(_) => {}
                Element::Constructed(_) => self.any(None),
                Element::Not(inner) => {
                    if graph == MatchedGraph::Everything {
                        self.closed(&inner.body, inner.graph);
                    }
                }
                Element::Group(group) => self.closed(&group.pattern, graph),
                Element::Combined(combined) => {
                    for source in &combined.sources {
                        self.closed(&source.elements, graph);
                    }
                }
            }
        }
    }
    fn closed(&mut self, elements: &'a [RuleElement], graph: MatchedGraph) {
        let mut inner = Self::new(DependencyKind::Closed);
        inner.elements(elements, graph);
        self.found.extend(inner.found);
    }
    fn pattern(&mut self, pattern: &'a TriplePattern, graph: MatchedGraph) {
        if graph == MatchedGraph::Everything {
            self.found.push((Cow::Borrowed(pattern), self.kind));
        }
    }
    fn path(&mut self, path: &Path) {
        match path {
            Path::Predicate(property) => self.any(Some(property)),
            Path::Inverse(path) | Path::Repeated(path, _) => self.path(path),
            Path::Sequence(parts) | Path::Alternative(parts) => {
                for part in parts {
                    self.path(part);
                }
            }
            Path::Negated(_) => self.any(None),
        }
    }
    fn any(&mut self, property: Option<&Iri<String>>) {
        self.found
            .push((Cow::Owned(TriplePattern::any(property)), self.kind));
    }
}
impl TriplePattern {
    /// Any triple, or any with this property.
    pub(super) fn any(property: Option<&Iri<String>>) -> Self {
        let variable = |name: &str| Variable::new(name.to_owned());
        Self {
            subject: TermPattern::Variable(variable("subject")),
            predicate: match property {
                Some(property) => PredicatePattern::Iri(property.clone()),
                None => PredicatePattern::Variable(variable("predicate")),
            },
            object: TermPattern::Variable(variable("object")),
        }
    }
}
