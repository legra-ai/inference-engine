use super::{DependencyGraph, DependencyKind, Rule, UnstratifiableRules, components::Components};
use datalog_structural_model::RuleIndex;
use serde::Serialize;
use std::collections::VecDeque;

/// Rules that run together, after all rules of the layers before. Both lists have the
/// order of the rule set.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Layer {
    /// Rules that run once, before the others, because they can make new terms: rules
    /// with a `SET`, a `GROUP`, or in the head a blank node or a triple term with a
    /// variable.
    // bounded: rules of one rule set.
    pub once: Vec<RuleIndex>,
    /// Rules that run until they find nothing new.
    // bounded: rules of one rule set.
    pub repeated: Vec<RuleIndex>,
}

impl DependencyGraph {
    /// Put each rule in the lowest layer in which it can be.
    pub(super) fn layers(&self, rules: &[Rule]) -> Result<Vec<Layer>, UnstratifiableRules> {
        let components = Components::new(self.len(), |rule, place| {
            let dependency = self.of(RuleIndex::new(rule)).get(place)?;
            Some(dependency.on.get())
        });
        let mut numbers = vec![0; self.len()];
        // A component comes after those that it depends on.
        for (component, members) in components.members.iter().enumerate() {
            let mut lowest = 0;
            for &rule in members {
                for dependency in self.of(RuleIndex::new(rule)) {
                    let on = dependency.on.get();
                    let closed = dependency.kind == DependencyKind::Closed;
                    if components.of[on] != component {
                        lowest = lowest.max(numbers[on] + usize::from(closed));
                    } else if closed {
                        let circle = self.circle(rule, on, &components.of);
                        let label = |rule: usize| rules[rule].label(rule);
                        return Err(UnstratifiableRules {
                            circle: circle.into_iter().map(label).collect(),
                        });
                    }
                }
            }
            for &rule in members {
                numbers[rule] = lowest;
            }
        }
        let count = numbers.iter().max().map_or(0, |highest| highest + 1);
        let mut layers = vec![Layer::default(); count];
        for (index, (rule, number)) in rules.iter().zip(numbers).enumerate() {
            let layer = &mut layers[number];
            let rules = if rule.runs_once() {
                &mut layer.once
            } else {
                &mut layer.repeated
            };
            rules.push(RuleIndex::new(index));
        }
        Ok(layers)
    }
    /// The rules on a shortest way from `start` over `next` back to `start`.
    fn circle(&self, start: usize, next: usize, components: &[usize]) -> Vec<usize> {
        let mut circle = vec![start];
        if next == start {
            return circle;
        }
        // Search backwards from the end, so that following `towards` leads there.
        // bounded: one entry per rule.
        let mut towards = vec![None; self.len()];
        let mut readers = vec![Vec::new(); self.len()];
        for rule in (0..self.len()).filter(|rule| components[*rule] == components[start]) {
            for dependency in self.of(RuleIndex::new(rule)) {
                readers[dependency.on.get()].push(rule);
            }
        }
        let mut pending = VecDeque::from([start]);
        while let Some(rule) = pending.pop_front() {
            for &reader in &readers[rule] {
                if reader != start && towards[reader].is_none() {
                    towards[reader] = Some(rule);
                    pending.push_back(reader);
                }
            }
        }
        let mut rule = next;
        while rule != start {
            circle.push(rule);
            let Some(following) = towards[rule] else {
                break;
            };
            rule = following;
        }
        circle
    }
}
