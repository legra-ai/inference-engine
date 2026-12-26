//! Rules that give the parts of new triples as node expressions.
use super::{choice::Choice, translation::Translation};
use crate::shacl::{
    ShapeError,
    expression::{Expression, ExpressionReader},
    vocabulary as v,
};
use crate::sparql_rl::{PredicatePattern, Rule, RuleFocus, TermPattern, TriplePattern};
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
        translation: &mut Translation<'_, '_>,
        name: Option<&Iri<String>>,
    ) -> Result<Vec<(Rule, RuleFocus)>, ShapeError> {
        let evaluation = &mut translation.evaluation;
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
                    let parts = [subject, predicate, object];
                    // What is no triple is left out.
                    let Some(head) = TriplePattern::of(parts.map(|part| &part.node)) else {
                        continue;
                    };
                    let elements = parts.map(|part| &part.elements);
                    rules.push(translation.rule(name, head, elements)?);
                }
            }
        }
        Ok(rules)
    }
}
impl TriplePattern {
    /// `None` if a constant is at a place where no triple can have it.
    pub(super) fn of([subject, predicate, object]: [&TermPattern; 3]) -> Option<Self> {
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
