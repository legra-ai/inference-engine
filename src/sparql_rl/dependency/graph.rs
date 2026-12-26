use super::overlap::{Overlap, Work};
use super::templates::Templates;
use crate::sparql_rl::{CheckError, Element, MatchedGraph, Rule, RuleElement, RuleLimits};
use crate::sparql_syntax::TriplePattern;
use datalog_structural_model::RuleIndex;
use serde::Serialize;
use std::collections::BTreeMap;

/// Whether a rule can run while the rule that it reads from is not complete.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub enum DependencyKind {
    /// It can, and runs again for new triples.
    Open,
    /// It has to wait, because of a `NOT` or because it runs only once.
    Closed,
}

/// The rule that another one reads from.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Dependency {
    /// The rule that concludes the triples.
    pub on: RuleIndex,
    /// Whether it has to be complete first.
    pub kind: DependencyKind,
}

/// For each rule of a rule set the rules that it depends on.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DependencyGraph {
    // bounded: `RuleLimits::rules` lists; `RuleLimits::comparisons` entries in all.
    dependencies: Vec<Vec<Dependency>>,
}
impl DependencyGraph {
    pub(in crate::sparql_rl) fn new(
        rules: &[Rule],
        limits: &RuleLimits,
    ) -> Result<Self, CheckError> {
        let templates = Templates::new(rules);
        let mut work = Work::new(limits.comparisons());
        let mut dependencies = Vec::with_capacity(rules.len());
        for rule in rules {
            // bounded: at most one entry per rule.
            let mut found = BTreeMap::new();
            for (pattern, kind) in Self::reads(rule) {
                for &(producer, template) in templates.candidates(pattern).into_iter().flatten() {
                    work.charge()?;
                    if found.get(&producer).is_some_and(|known| *known >= kind) {
                        continue;
                    }
                    if Overlap::exists(pattern, template, &mut work)? {
                        found.insert(producer, kind);
                    }
                }
            }
            let entry = |(on, kind)| Dependency {
                on: RuleIndex::new(on),
                kind,
            };
            dependencies.push(found.into_iter().map(entry).collect());
        }
        Ok(Self { dependencies })
    }
    /// The patterns of a rule that match what other rules conclude.
    // bounded: `RuleLimits::body_elements`.
    fn reads(rule: &Rule) -> Vec<(&TriplePattern, DependencyKind)> {
        let mut reads = Vec::new();
        let outside = if rule.runs_once() {
            DependencyKind::Closed
        } else {
            DependencyKind::Open
        };
        for part in &rule.body {
            match &part.element {
                Element::Target(target) => reads.push((&target.pattern, outside)),
                _ if rule.graph == MatchedGraph::Base => {}
                Element::Triple(pattern) => reads.push((pattern, outside)),
                Element::Not(inner) if inner.graph == MatchedGraph::Everything => {
                    reads.extend(Self::closed(&inner.body));
                }
                Element::Group(group) => reads.extend(Self::closed(&group.pattern)),
                Element::Not(_) | Element::Filter(_) | Element::Set(_) | Element::Conforming(_) => {
                }
            }
        }
        reads
    }
    fn closed(elements: &[RuleElement]) -> impl Iterator<Item = (&TriplePattern, DependencyKind)> {
        elements.iter().filter_map(|part| match &part.element {
            Element::Triple(pattern) => Some((pattern, DependencyKind::Closed)),
            _ => None,
        })
    }
    /// The rules that this one depends on, in the order of the rule set. Empty for a
    /// number that no rule has.
    #[must_use]
    pub fn of(&self, rule: RuleIndex) -> &[Dependency] {
        self.dependencies.get(rule.get()).map_or(&[], Vec::as_slice)
    }
    pub(in crate::sparql_rl) const fn len(&self) -> usize {
        self.dependencies.len()
    }
}
