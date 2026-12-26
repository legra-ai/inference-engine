//! Property paths with `|` and `!` that are one step.
use super::{PartKind, UnsupportedSparql};
use crate::sparql_syntax::{
    Expression, Path, PathPattern, PredicatePattern, TermPattern, TriplePattern, Variable,
};
use iri_rfc3987::Iri;
use std::collections::HashSet;

/// Properties that one step can have, or cannot have.
struct Choice {
    // bounded: written out in one path.
    properties: Vec<Iri<String>>,
    is_negated: bool,
    is_inverse: bool,
}
impl Choice {
    /// `None` if one triple pattern does not find each solution as often as the path does.
    fn of(path: Path) -> Option<Self> {
        match path {
            Path::Negated(set) => {
                let (properties, is_inverse) = match (set.forwards, set.backwards) {
                    (Some(properties), None) => (properties, false),
                    (None, Some(properties)) => (properties, true),
                    _ => return None,
                };
                Some(Self {
                    properties,
                    is_negated: true,
                    is_inverse,
                })
            }
            Path::Alternative(parts) => {
                let mut choice: Option<Self> = None;
                for part in parts {
                    let next = Self::of(part).filter(|next| !next.is_negated)?;
                    match &mut choice {
                        None => choice = Some(next),
                        Some(all) if all.is_inverse == next.is_inverse => {
                            all.properties.extend(next.properties);
                        }
                        Some(_) => return None,
                    }
                }
                // With a property that is there twice, each solution comes twice.
                choice.filter(|all| {
                    let mut seen = HashSet::new();
                    all.properties.iter().all(|property| seen.insert(property))
                })
            }
            Path::Predicate(property) => Some(Self {
                properties: vec![property],
                is_negated: false,
                is_inverse: false,
            }),
            Path::Inverse(path) => Self::of(*path).map(|choice| Self {
                is_inverse: !choice.is_inverse,
                ..choice
            }),
            Path::Sequence(_) | Path::Repeated(..) => None,
        }
    }
}
impl PathPattern {
    /// The parts that say the same, for a path without a sequence around it. For `|` and `!` these
    /// are a pattern with a variable in the place of the predicate, and a filter for that.
    /// `predicate` is a variable that nothing else uses.
    // bounded: at most two.
    pub(in crate::sparql_rl) fn parts(
        self,
        predicate: Variable,
    ) -> Result<Vec<PartKind>, UnsupportedSparql> {
        if matches!(self.path, Path::Repeated(..)) {
            let is_triple = |end: &TermPattern| matches!(end, TermPattern::Triple(_));
            let has_triple = self.ends().into_iter().any(is_triple);
            return match has_triple {
                true => Err(UnsupportedSparql::PathTerm),
                false => Ok(vec![PartKind::Path(self)]),
            };
        }
        let Some(choice) = Choice::of(self.path) else {
            return Err(UnsupportedSparql::Path);
        };
        let (subject, object) = match choice.is_inverse {
            true => (self.object, self.subject),
            false => (self.subject, self.object),
        };
        let pattern = TriplePattern {
            subject,
            predicate: PredicatePattern::Variable(predicate.clone()),
            object,
        };
        let candidates = choice.properties.into_iter().map(Expression::Iri);
        let condition = Expression::In {
            value: Box::new(Expression::Variable(predicate)),
            negated: choice.is_negated,
            candidates: candidates.collect(),
        };
        Ok(vec![PartKind::Triple(pattern), PartKind::Filter(condition)])
    }
}
