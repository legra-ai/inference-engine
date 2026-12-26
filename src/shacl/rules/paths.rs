//! Where the paths of node expressions lead, and the instances of classes.
use super::{
    choice::Choice,
    evaluation::{Evaluated, Evaluation},
};
use crate::shacl::{EvaluationFailure, expression::Expression, vocabulary as v};
use crate::sparql_rl::{Element, PredicatePattern, Target, TermPattern, TriplePattern};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use shacl_structural_model::ShaclPath;

/// One property of a path, forwards or backwards.
#[derive(Clone, Copy)]
pub(super) struct Step<'p> {
    property: &'p Iri<String>,
    is_inverse: bool,
}

impl Evaluation<'_> {
    /// The nodes at the end of a path.
    pub(super) fn path_values(
        &mut self,
        path: &ShaclPath,
        start: Option<&Expression>,
    ) -> Evaluated<Vec<Choice>> {
        let starts = match start {
            None => vec![Choice::of(self.focus()?)],
            Some(start) => match Self::length(start) {
                Some(0) => return Ok(Vec::new()),
                // Each choice is for other cases.
                Some(1) => self.nodes(start)?,
                Some(_) => {
                    let failure = EvaluationFailure::SeveralFocusNodes;
                    return Err(self.failure(v::FOCUS_NODE, failure));
                }
                // Whether it fails depends on the data.
                None => return self.unsupported(v::FOCUS_NODE),
            },
        };
        let ways = self.ways(path, false)?;
        self.refuse_too_many(starts.len().saturating_mul(ways.len()))?;
        let mut all = Vec::new();
        for start in &starts {
            for way in &ways {
                all.extend(self.walk(start.clone(), way));
            }
        }
        Ok(all)
    }
    /// The sequences of properties that a path stands for.
    pub(super) fn ways<'p>(
        &self,
        path: &'p ShaclPath,
        is_inverse: bool,
    ) -> Evaluated<Vec<Vec<Step<'p>>>> {
        Ok(match path {
            ShaclPath::Predicate(property) => vec![vec![Step {
                property,
                is_inverse,
            }]],
            ShaclPath::Inverse(path) => self.ways(path, !is_inverse)?,
            ShaclPath::Alternative(paths) => {
                let mut all = Vec::new();
                for path in paths {
                    all.extend(self.ways(path, is_inverse)?);
                    self.refuse_too_many(all.len())?;
                }
                all
            }
            ShaclPath::ZeroOrOne(path) => {
                let mut all = self.ways(path, is_inverse)?;
                all.push(Vec::new());
                all
            }
            ShaclPath::Sequence(paths) => {
                let mut all = vec![Vec::new()];
                let mut parts: Vec<_> = paths.iter().collect();
                if is_inverse {
                    parts.reverse();
                }
                for part in parts {
                    let ways = self.ways(part, is_inverse)?;
                    self.refuse_too_many(all.len().saturating_mul(ways.len()))?;
                    let longer = all
                        .iter()
                        .flat_map(|way| ways.iter().map(|next| [&way[..], next].concat()));
                    all = longer.collect();
                }
                all
            }
            ShaclPath::ZeroOrMore(_) => return self.unsupported(v::ZERO_OR_MORE),
            ShaclPath::OneOrMore(_) => return self.unsupported(v::ONE_OR_MORE),
        })
    }
    /// `None` if no graph has such triples.
    pub(super) fn walk(&mut self, start: Choice, way: &[Step<'_>]) -> Option<Choice> {
        let mut choice = start;
        for step in way {
            let next = TermPattern::Variable(self.fresh());
            let here = std::mem::replace(&mut choice.node, next.clone());
            let (subject, object) = match step.is_inverse {
                true => (next, here),
                false => (here, next),
            };
            if !matches!(subject, TermPattern::Variable(_) | TermPattern::Iri(_)) {
                return None;
            }
            choice.elements.push(
                Element::Triple(TriplePattern {
                    subject,
                    predicate: PredicatePattern::Iri(step.property.clone()),
                    object,
                })
                .here(),
            );
        }
        Some(choice)
    }
    pub(super) fn instances(&mut self, classes: &Expression) -> Evaluated<Vec<Choice>> {
        let Some(classes) = Self::constants(classes) else {
            return self.unsupported(v::INSTANCES_OF);
        };
        let choices = classes.into_iter().map(|class| {
            let Term::Iri(class) = class else {
                return Err(self.failure(v::INSTANCES_OF, EvaluationFailure::NoClass));
            };
            let node = self.fresh();
            let target = Target::instances(node.clone(), self.fresh(), class.clone());
            Ok(Choice {
                elements: vec![Element::Target(target).here()],
                node: TermPattern::Variable(node),
            })
        });
        choices.collect()
    }
}
