//! Which rules run.
use super::Purpose;
use crate::shacl::{
    IllFormed, ShapeError, ShapeProblem, ShapesGraph, discovery::Kinds, error::Role,
    values::Values, vocabulary as v,
};
use rdf_structural_model::Term;
use std::collections::HashSet;

/// The rules to run, in the order of the shapes graph.
#[derive(Default)]
pub(super) struct Selection<'g> {
    // bounded: by the statements of the shapes graph, as is the set.
    pub rules: Vec<&'g Term>,
    /// Those in a rule set for the order of SPARQL RL, and one such rule set.
    pub ordered: HashSet<&'g Term>,
    pub ordered_by: Option<&'g Term>,
}
/// Finds them.
pub(super) struct Selector<'g, 'k> {
    pub graph: &'g ShapesGraph,
    pub kinds: &'k Kinds<'g>,
}
impl<'g> Selector<'g, '_> {
    const fn set(&self, id: &'g Term) -> Values<'g> {
        Values {
            graph: self.graph,
            id,
            role: Role::RuleSet,
        }
    }
    pub fn select(&self, purpose: Purpose) -> Result<Selection<'g>, ShapeError> {
        let graph = self.graph;
        let mut asks_for_all = false;
        // bounded: by the statements of the shapes graph, as all below.
        let mut asked = Vec::new();
        for node in graph.subjects() {
            for value in graph.objects(node, v::ENTAILMENT) {
                if v::is(value, v::RULES_ENTAILMENT) {
                    asks_for_all = true;
                } else if self.kinds.rule_sets.has(value) {
                    asked.push(value);
                } else {
                    let place = Values {
                        graph,
                        id: node,
                        role: Role::Shape,
                    };
                    return Err(place.error(v::ENTAILMENT, ShapeProblem::Unsupported));
                }
            }
        }
        if asked.is_empty() && !asks_for_all && purpose == Purpose::Validation {
            return Ok(Selection::default());
        }
        let is_default = asks_for_all || asked.is_empty();
        let sets = match is_default {
            true => {
                let is_set = |node: &&Term| self.kinds.rule_sets.has(node);
                graph.subjects().filter(is_set).collect()
            }
            false => self.with_included(asked)?,
        };
        let mut selection = Selection::default();
        let mut seen = HashSet::new();
        let mut take = |rule| {
            if seen.insert(rule) {
                selection.rules.push(rule);
            }
        };
        if is_default {
            for node in graph.subjects() {
                if self.kinds.rules.has(node) {
                    take(node);
                }
                graph.objects(node, v::RULE).for_each(&mut take);
            }
        }
        for set in &sets {
            for rule in graph.objects(set, v::HAS_RULE) {
                if !matches!(rule, Term::Iri(_) | Term::BlankNode(_)) {
                    return Err(self.set(set).ill_formed(v::HAS_RULE, IllFormed::NoNode));
                }
                take(rule);
            }
        }
        for set in sets {
            if self.has_order(set)? {
                for part in self.with_included(vec![set])? {
                    let rules = graph.objects(part, v::HAS_RULE);
                    selection.ordered.extend(rules);
                }
                selection.ordered_by = Some(set);
            }
        }
        Ok(selection)
    }
    /// These rule sets, and all that they include.
    fn with_included(&self, mut open: Vec<&'g Term>) -> Result<Vec<&'g Term>, ShapeError> {
        let mut sets = Vec::new();
        let mut seen = HashSet::new();
        open.reverse();
        while let Some(set) = open.pop() {
            if !seen.insert(set) {
                continue;
            }
            sets.push(set);
            for included in self.graph.objects(set, v::INCLUDES) {
                self.set(set).iri(v::INCLUDES, included)?;
                open.push(included);
            }
        }
        Ok(sets)
    }
    /// Whether a rule set asks for the order of SPARQL RL.
    fn has_order(&self, set: &'g Term) -> Result<bool, ShapeError> {
        let place = self.set(set);
        let mut has_order = false;
        for processor in place.all(v::PROCESSOR) {
            match place.typed(processor, v::XSD_STRING) {
                Some("SRL" | "SRL 1.2") => has_order = true,
                _ => return Err(place.error(v::PROCESSOR, ShapeProblem::Processor)),
            }
        }
        Ok(has_order)
    }
}
