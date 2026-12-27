//! The patterns of a rule that match what other rules conclude.
use super::graph::DependencyKind;
use crate::sparql_rl::{Element, MatchedGraph, Rule, RuleElement};
use crate::sparql_syntax::{
    Path, PathPattern, PredicatePattern, TermPattern, TriplePattern, Variable,
};
use iri_rfc3987::Iri;
use std::borrow::Cow;
use std::collections::HashSet;

/// A pattern, and whether its rule has to wait for all triples that match.
pub(super) type Read<'a> = (Cow<'a, TriplePattern>, DependencyKind);

/// The patterns that a sequence of elements reads.
pub(super) struct Reads<'a> {
    // bounded: `RuleLimits::body_elements`, and the properties in the paths.
    found: Vec<Read<'a>>,
    kind: DependencyKind,
    /// The terms that are nodes when a path is next. One without steps that starts at none of
    /// them reads the nodes of the whole graph.
    known: HashSet<&'a TermPattern>,
}
impl<'a> Reads<'a> {
    pub fn of(rule: &'a Rule) -> Vec<Read<'a>> {
        let outside = if rule.runs_once() {
            DependencyKind::Closed
        } else {
            DependencyKind::Open
        };
        let mut reads = Self::new(outside, HashSet::new());
        reads.elements(&rule.body, rule.graph);
        reads.found
    }
    const fn new(kind: DependencyKind, known: HashSet<&'a TermPattern>) -> Self {
        Self {
            found: Vec::new(),
            kind,
            known,
        }
    }
    fn elements(&mut self, elements: &'a [RuleElement], graph: MatchedGraph) {
        // bounded: the elements.
        let mut paths = Vec::new();
        for part in elements {
            match &part.element {
                Element::Target(target) => self.pattern(&target.pattern, MatchedGraph::Everything),
                Element::Triple(pattern) => self.pattern(pattern, graph),
                Element::Path(path) => paths.push(&path.pattern),
                Element::Filter(_) | Element::Conforming(_) => {}
                Element::Constructed(_) => self.any(None),
                Element::Set(_) => self.paths(&mut paths, graph),
                Element::Not(inner) => {
                    self.paths(&mut paths, graph);
                    if graph == MatchedGraph::Everything {
                        self.closed(&inner.body, inner.graph, self.known.clone());
                    }
                }
                Element::Group(group) => {
                    self.paths(&mut paths, graph);
                    self.closed(&group.pattern, graph, HashSet::new());
                }
            }
        }
        self.paths(&mut paths, graph);
    }
    fn closed(
        &mut self,
        elements: &'a [RuleElement],
        graph: MatchedGraph,
        known: HashSet<&'a TermPattern>,
    ) {
        let mut inner = Self::new(DependencyKind::Closed, known);
        inner.elements(elements, graph);
        self.found.extend(inner.found);
    }
    fn pattern(&mut self, pattern: &'a TriplePattern, graph: MatchedGraph) {
        self.known.extend([&pattern.subject, &pattern.object]);
        if graph == MatchedGraph::Everything {
            self.found.push((Cow::Borrowed(pattern), self.kind));
        }
    }
    /// The paths of one block, in the order in which one can start where another one leads.
    fn paths(&mut self, paths: &mut Vec<&'a PathPattern>, graph: MatchedGraph) {
        while !paths.is_empty() {
            let is_known = |end: &TermPattern| {
                self.known.contains(end)
                    || matches!(end, TermPattern::Iri(_) | TermPattern::Literal(_))
            };
            let next = paths
                .iter()
                .position(|path| path.ends().into_iter().any(is_known));
            let path = paths.remove(next.unwrap_or_default());
            if graph == MatchedGraph::Everything {
                if next.is_none() {
                    self.any(None);
                }
                self.path(&path.path);
            }
            // Without steps, it can end at a value that is no node.
            let is_node = path.ends().into_iter().any(|end| self.known.contains(end));
            if is_node || next.is_none() || !path.path.has_zero() {
                self.known.extend(path.ends());
            }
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
    /// Any triple, or any with this property.
    fn any(&mut self, property: Option<&Iri<String>>) {
        let variable = |name: &str| Variable::new(name.to_owned());
        let pattern = TriplePattern {
            subject: TermPattern::Variable(variable("subject")),
            predicate: match property {
                Some(property) => PredicatePattern::Iri(property.clone()),
                None => PredicatePattern::Variable(variable("predicate")),
            },
            object: TermPattern::Variable(variable("object")),
        };
        self.found.push((Cow::Owned(pattern), self.kind));
    }
}
