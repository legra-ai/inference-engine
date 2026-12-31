//! Which paths of a rule certainly start and end at nodes of the graph.
//!
//! A path that can have no steps leads from a value to itself only if that is a node. Where the
//! rest of the rule shows that it is one, the rule does not depend on all facts.
use crate::sparql_rl::{Element, MatchedGraph, PathStart, RepeatedPath, Rule, RuleElement};
use crate::sparql_syntax::{Expression, TermPattern, TriplePattern};
use std::collections::HashMap;

/// Terms that are nodes in every solution so far, and whether they are nodes of the base graph.
// bounded: the terms that one rule names.
#[derive(Clone, Default)]
struct Nodes(HashMap<TermPattern, bool>);

impl Rule {
    /// Note where its paths start at nodes anyway.
    pub(super) fn find_nodes(&mut self) {
        Nodes::default().elements(&mut self.body, self.graph);
    }
}
impl Nodes {
    fn elements(&mut self, elements: &mut [RuleElement], graph: MatchedGraph) {
        // bounded: the elements.
        let mut paths = Vec::new();
        for part in elements {
            match &mut part.element {
                Element::Target(target) => self.pattern(&target.pattern, MatchedGraph::Everything),
                Element::Triple(pattern) => self.pattern(pattern, graph),
                Element::Path(path) => paths.push(path),
                // No query has a combined one.
                Element::Filter(_)
                | Element::Conforming(_)
                | Element::Constructed(_)
                | Element::Combined(_) => {}
                Element::Set(set) => {
                    self.paths(std::mem::take(&mut paths), graph);
                    if let Expression::Variable(other) = &set.expression {
                        let other = self.0.get(&TermPattern::Variable(other.clone()));
                        let copy = TermPattern::Variable(set.variable.clone());
                        self.0.extend(other.map(|of_base| (copy, *of_base)));
                    }
                }
                Element::Not(inner) => {
                    self.paths(std::mem::take(&mut paths), graph);
                    let graph = match graph {
                        MatchedGraph::Everything => inner.graph,
                        MatchedGraph::Base => MatchedGraph::Base,
                    };
                    self.clone().elements(&mut inner.body, graph);
                }
                Element::Group(group) => {
                    self.paths(std::mem::take(&mut paths), graph);
                    let mut inner = Self::default();
                    inner.elements(&mut group.pattern, graph);
                    let keys = group.keys.iter().cloned().map(TermPattern::Variable);
                    let keys = keys.filter_map(|key| inner.0.remove_entry(&key));
                    self.0.extend(keys);
                }
            }
        }
        self.paths(paths, graph);
    }
    fn pattern(&mut self, pattern: &TriplePattern, graph: MatchedGraph) {
        self.add([&pattern.subject, &pattern.object], graph);
    }
    fn add(&mut self, terms: [&TermPattern; 2], graph: MatchedGraph) {
        for term in terms {
            *self.0.entry(term.clone()).or_default() |= graph == MatchedGraph::Base;
        }
    }
    /// Whether an end of a path is a node there. Then both are, as a step is between two nodes.
    fn has_end(&self, path: &RepeatedPath, graph: MatchedGraph) -> bool {
        let known = path.pattern.ends().map(|end| self.0.get(end));
        let mut known = known.into_iter().flatten();
        known.any(|of_base| *of_base || graph == MatchedGraph::Everything)
    }
    /// The paths of one block.
    fn paths(&mut self, paths: Vec<&mut RepeatedPath>, graph: MatchedGraph) {
        let (mut paths, stepping): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .partition(|path| path.pattern.path.can_be_empty());
        for path in stepping {
            self.settle(path, graph);
        }
        while let Some(first) = paths.pop() {
            // Without any steps, all ends of these are one term.
            let mut joined = vec![first];
            while let Some(next) = paths.iter().position(|path| {
                let ends = path.pattern.ends();
                let mut all = joined.iter().flat_map(|one| one.pattern.ends());
                all.any(|end| ends.contains(&end))
            }) {
                joined.push(paths.swap_remove(next));
            }
            if joined.iter().any(|path| self.has_end(path, graph)) || Self::has_step(&joined) {
                for path in joined {
                    self.settle(path, graph);
                }
                continue;
            }
            for path in joined {
                if self.has_end(path, graph) {
                    self.settle(path, graph);
                } else if path.needs_nodes() {
                    self.add(path.pattern.ends(), graph);
                }
            }
        }
    }
    fn settle(&mut self, path: &mut RepeatedPath, graph: MatchedGraph) {
        path.start = PathStart::Known;
        self.add(path.pattern.ends(), graph);
    }
    /// Whether some paths that share their ends name two IRIs. No term is equal to both, so each
    /// term on the way has a step to another one.
    fn has_step(joined: &[&mut RepeatedPath]) -> bool {
        let ends = joined.iter().flat_map(|path| path.pattern.ends());
        let mut names = ends.filter(|end| matches!(end, TermPattern::Iri(_)));
        let first = names.next();
        names.any(|name| Some(name) != first)
    }
}
