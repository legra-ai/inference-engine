use super::overlap::{Overlap, Work};
use super::reads::Reads;
use super::templates::Templates;
use crate::sparql_rl::{CheckError, Rule, RuleLimits};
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
            let reads = Reads::of(rule);
            for (pattern, kind) in &reads {
                let kind = *kind;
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
