//! What the parts of a pattern name, and their order in a rule.
use super::{Part, PartKind, Pattern};
use crate::sparql_rl::MatchedGraph;
use crate::sparql_syntax::Variable;
use std::collections::HashSet;

impl Pattern {
    /// The graph that it matches, and what it matches there.
    pub(super) fn graph(mut self) -> (MatchedGraph, Self) {
        if let [
            Part {
                kind: PartKind::Base(inner),
                ..
            },
        ] = &mut self.parts[..]
        {
            return (MatchedGraph::Base, std::mem::take(inner));
        }
        (MatchedGraph::Everything, self)
    }
    /// Every variable to which it gives a value.
    pub(super) fn visit_given<'a>(&'a self, visitor: &mut dyn FnMut(&'a Variable)) {
        for part in &self.parts {
            part.visit_given(visitor);
        }
    }
}
impl Part {
    pub(super) fn visit_given<'a>(&'a self, visitor: &mut dyn FnMut(&'a Variable)) {
        match &self.kind {
            PartKind::Triple(triple) => triple.visit_variables(&mut |variable| visitor(variable)),
            PartKind::Path(path) => path
                .pattern
                .visit_variables(&mut |variable| visitor(variable)),
            PartKind::Bind(bind) => visitor(&bind.variable),
            PartKind::Base(inner) | PartKind::Nested(inner) => inner.visit_given(visitor),
            PartKind::Select(select) => {
                let aggregates = select.projection.aggregates.iter();
                let results = aggregates.map(|aggregate| &aggregate.variable);
                select
                    .projection
                    .variables
                    .iter()
                    .chain(results)
                    .for_each(visitor);
            }
            PartKind::Missing(_) | PartKind::Filter(_) | PartKind::Absent(_) => {}
        }
    }
    /// Whether it only tests solutions, and one of its variables is among these.
    fn tests_any_of(&self, variables: &HashSet<&Variable>) -> bool {
        let mut found = false;
        let mut look = |variable: &Variable| found |= variables.contains(variable);
        match &self.kind {
            PartKind::Filter(condition) => condition.visit_variables(&mut look),
            PartKind::Absent(pattern) => pattern.visit_all(&mut look),
            _ => {}
        }
        found
    }
}
impl Pattern {
    /// Every variable that it names.
    fn visit_all(&self, visitor: &mut dyn FnMut(&Variable)) {
        for part in &self.parts {
            part.visit_given(&mut |variable| visitor(variable));
            match &part.kind {
                PartKind::Filter(condition) => {
                    condition.visit_variables(&mut |variable| visitor(variable));
                }
                PartKind::Bind(bind) | PartKind::Missing(bind) => {
                    bind.expression
                        .visit_variables(&mut |variable| visitor(variable));
                }
                PartKind::Absent(inner) | PartKind::Base(inner) | PartKind::Nested(inner) => {
                    inner.visit_all(visitor);
                }
                PartKind::Triple(_) | PartKind::Path(_) | PartKind::Select(_) => {}
            }
        }
    }
    /// The same parts, with each test after the parts that give its variables a value.
    pub(super) fn ordered(self, known: &HashSet<Variable>) -> Self {
        let mut moved = vec![false; self.parts.len()];
        // Variables that get their first value later on.
        let mut later = HashSet::new();
        for (index, part) in self.parts.iter().enumerate().rev() {
            moved[index] = part.tests_any_of(&later);
            part.visit_given(&mut |variable| {
                later.insert(variable);
            });
        }
        // The first value of a variable is what counts.
        let mut seen: HashSet<&Variable> = known.iter().collect();
        for (index, part) in self.parts.iter().enumerate() {
            if moved[index] {
                let mut waits = false;
                let mut look = |variable: &Variable| {
                    waits |= later.contains(variable) && !seen.contains(variable);
                };
                match &part.kind {
                    PartKind::Filter(condition) => condition.visit_variables(&mut look),
                    PartKind::Absent(pattern) => pattern.visit_all(&mut look),
                    _ => {}
                }
                moved[index] = waits;
            }
            part.visit_given(&mut |variable| {
                seen.insert(variable);
            });
        }
        let parts = self.parts.into_iter().zip(moved);
        let (last, first): (Vec<_>, Vec<_>) = parts.partition(|(_, is_moved)| *is_moved);
        Self {
            parts: first
                .into_iter()
                .chain(last)
                .map(|(part, _)| part)
                .collect(),
        }
    }
}
