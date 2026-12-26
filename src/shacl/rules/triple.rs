//! Rules that give the parts of new triples as node expressions.
use super::{
    evaluation::{Choice, Evaluation},
    place::Place,
};
use crate::shacl::{
    ShapeError, ShapeProblem,
    expression::{Expression, ExpressionReader},
    values::Values,
    vocabulary as v,
};
use crate::sparql_rl::{
    Element, MatchedGraph, Position, PredicatePattern, Rule, RuleFocus, RuleLimits, Target,
    TermPattern, TriplePattern,
};
use iri_rfc3987::Iri;

/// The expressions of a rule, if it has them. Otherwise that part is the focus node.
pub(super) struct TripleRule {
    subject: Option<Expression>,
    predicate: Option<Expression>,
    object: Option<Expression>,
}
impl TripleRule {
    pub fn read(reader: ExpressionReader<'_, '_>) -> Result<Self, ShapeError> {
        Ok(Self {
            subject: reader.value(v::SUBJECT)?,
            predicate: reader.value(v::PREDICATE)?,
            object: reader.value(v::OBJECT)?,
        })
    }
    /// One rule for each combination of what the expressions can give at a place.
    pub fn rules(
        &self,
        rule: Values<'_>,
        name: Option<&Iri<String>>,
        place: &Place,
        limits: &RuleLimits,
    ) -> Result<Vec<(Rule, RuleFocus)>, ShapeError> {
        let mut target = None;
        let (focus, runs_for) = match place {
            Place::Global => (None, RuleFocus::Graph),
            Place::Node(node) => (Some(node.term()), RuleFocus::Node(node.clone())),
            Place::Pattern(pattern) => {
                target = Some(Element::Target(pattern.as_ref().clone()).here());
                let this = TermPattern::Variable(Target::node());
                (Some(this), RuleFocus::Target)
            }
        };
        let mut evaluation = Evaluation {
            rule,
            focus,
            most: limits.rules(),
            names: 0,
        };
        let mut parts = Vec::with_capacity(3);
        for expression in [&self.subject, &self.predicate, &self.object] {
            parts.push(match expression {
                Some(expression) => evaluation.nodes(expression)?,
                // A global rule has none here, and does not fail.
                None => evaluation.focus.iter().cloned().map(Choice::of).collect(),
            });
        }
        let widths = parts.iter().map(Vec::len);
        evaluation.refuse_too_many(widths.fold(1, usize::saturating_mul))?;
        let [subjects, predicates, objects] = &parts[..] else {
            unreachable!("a triple has three parts");
        };
        // bounded: `RuleLimits::rules`.
        let mut rules = Vec::new();
        for subject in subjects {
            for predicate in predicates {
                for object in objects {
                    let head = TriplePattern::of([&subject.node, &predicate.node, &object.node]);
                    // What is no triple is left out.
                    let Some(head) = head else { continue };
                    if matches!(&head.predicate, PredicatePattern::Iri(iri) if iri.as_str() == v::TEMPORARY)
                    {
                        return Err(rule.error(v::PREDICATE, ShapeProblem::Unsupported));
                    }
                    let elements = [subject, predicate, object].map(|part| &part.elements);
                    let elements = target.iter().chain(elements.into_iter().flatten());
                    let body: Vec<_> = elements.cloned().collect();
                    if body.len() > limits.body_elements() {
                        return Err(rule.error(v::OBJECT, ShapeProblem::TooLarge));
                    }
                    let rule = Rule {
                        position: Position::START,
                        source: None,
                        name: name.cloned(),
                        head: vec![head],
                        graph: MatchedGraph::Everything,
                        body,
                    };
                    rules.push((rule, runs_for.clone()));
                }
            }
        }
        Ok(rules)
    }
}
impl TriplePattern {
    /// `None` if a constant is at a place where no triple can have it.
    fn of([subject, predicate, object]: [&TermPattern; 3]) -> Option<Self> {
        let predicate = match predicate {
            TermPattern::Iri(iri) => PredicatePattern::Iri(iri.clone()),
            TermPattern::Variable(variable) => PredicatePattern::Variable(variable.clone()),
            _ => return None,
        };
        let is_subject = matches!(subject, TermPattern::Iri(_) | TermPattern::Variable(_));
        is_subject.then(|| Self {
            subject: subject.clone(),
            predicate,
            object: object.clone(),
        })
    }
}
