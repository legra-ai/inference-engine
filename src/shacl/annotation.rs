//! What a shapes graph says about single constraints of a shape: their severity, their messages,
//! and whether they are out of use.
use super::{
    Constraint, IllFormed, ShapeError, ShapesGraph,
    values::{Switch, Values},
    vocabulary as v,
};
use rdf_structural_model::{Literal, Subject, Term};
use shacl_structural_model::Severity;
use std::collections::{HashMap, HashSet};

/// A constraint, and the statements that declare it.
pub(super) struct Declared<'g, C = Constraint> {
    pub constraint: C,
    /// The parameters, each with its value if the shape can have several.
    // bounded: by the parameters of a constraint.
    by: Vec<(&'g str, Option<&'g Term>)>,
}
impl<'g, C> Declared<'g, C> {
    /// By a parameter that a shape has once.
    pub fn once(property: &'g str, constraint: C) -> Self {
        Self {
            constraint,
            by: vec![(property, None)],
        }
    }
    /// By one of the values of a parameter.
    pub fn by(property: &'g str, value: &'g Term, constraint: C) -> Self {
        Self {
            constraint,
            by: vec![(property, Some(value))],
        }
    }
    /// And by another parameter, if the shape has it.
    pub fn with(mut self, property: &'g str) -> Self {
        self.by.push((property, None));
        self
    }
}
/// What a constraint has in place of what its shape has.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Annotation {
    pub severity: Option<Severity>,
    // bounded: by the statements of the shapes graph.
    pub messages: Vec<Literal>,
    /// The expression that says whether the constraint is out of use for a focus node.
    pub switch: Option<Term>,
}
/// A statement about a shape, and a node that says something about the statement.
struct Reified<'g> {
    predicate: &'g str,
    object: &'g Term,
    reifier: &'g Term,
}
/// The statements that others are about, by their subjects.
// bounded: by the statements of the shapes graph.
pub(super) struct Annotations<'g>(HashMap<Term, Vec<Reified<'g>>>);
impl<'g> Annotations<'g> {
    const KINDS: [&'static str; 3] = [v::SEVERITY, v::MESSAGE, v::DEACTIVATED];

    pub fn new(graph: &'g ShapesGraph) -> Self {
        let mut found: HashMap<_, Vec<_>> = HashMap::new();
        for reifier in graph.subjects() {
            let is_used = |kind: &&str| graph.objects(reifier, kind).next().is_some();
            if !Self::KINDS.iter().any(is_used) {
                continue;
            }
            for statement in graph.objects(reifier, v::REIFIES) {
                let Term::Triple(statement) = statement else {
                    continue;
                };
                let subject = match statement.subject() {
                    Subject::Iri(iri) => Term::Iri(iri.clone()),
                    Subject::BlankNode(node) => Term::BlankNode(node.clone()),
                    // This is no shape.
                    _ => continue,
                };
                found.entry(subject).or_default().push(Reified {
                    predicate: statement.predicate().as_str(),
                    object: statement.object(),
                    reifier,
                });
            }
        }
        Self(found)
    }
    /// The values of a property of the nodes that are about some statements of a shape.
    fn values(&self, shape: Values<'g>, by: &[(&str, Option<&Term>)], kind: &str) -> Vec<&'g Term> {
        // bounded: by the statements of the shapes graph.
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        for reified in self.0.get(shape.id).into_iter().flatten() {
            let is_it = |(property, value): &(&str, Option<&Term>)| {
                *property == reified.predicate && value.is_none_or(|value| value == reified.object)
            };
            if by.iter().any(is_it) {
                let values = shape.graph.objects(reified.reifier, kind);
                found.extend(values.filter(|value| seen.insert(*value)));
            }
        }
        found
    }
    fn one(
        &self,
        shape: Values<'g>,
        by: &[(&str, Option<&Term>)],
        kind: &str,
    ) -> Result<Option<&'g Term>, ShapeError> {
        match self.values(shape, by, kind)[..] {
            [] => Ok(None),
            [value] => Ok(Some(value)),
            _ => Err(shape.ill_formed(kind, IllFormed::SeveralValues)),
        }
    }
    /// Whether a statement of a shape has an effect.
    pub fn switch(
        &self,
        shape: Values<'g>,
        property: &str,
        value: &Term,
    ) -> Result<Switch<'g>, ShapeError> {
        self.switch_by(shape, &[(property, Some(value))])
    }
    fn switch_by(
        &self,
        shape: Values<'g>,
        by: &[(&str, Option<&Term>)],
    ) -> Result<Switch<'g>, ShapeError> {
        let value = self.one(shape, by, v::DEACTIVATED)?;
        value.map_or(Ok(Switch::On), |value| shape.switch_of(value))
    }
    /// What is said about a constraint. `None` if it is deactivated.
    pub fn about<C>(
        &self,
        shape: Values<'g>,
        declared: &Declared<'_, C>,
    ) -> Result<Option<Annotation>, ShapeError> {
        let by = &declared.by;
        if !self.0.contains_key(shape.id) {
            return Ok(Some(Annotation::default()));
        }
        let switch = match self.switch_by(shape, by)? {
            Switch::Off => return Ok(None),
            Switch::On => None,
            Switch::Given(expression) => Some(expression.clone()),
        };
        let severity = self.one(shape, by, v::SEVERITY)?;
        let severity = severity.map(|severity| shape.severity(severity));
        let messages = self.values(shape, by, v::MESSAGE).into_iter();
        Ok(Some(Annotation {
            severity: severity.transpose()?,
            messages: shape.messages(messages)?,
            switch,
        }))
    }
    /// A deactivated statement that declares no constraint. SHACL does not say what that means.
    pub fn without_meaning(&self, shape: Values<'g>) -> bool {
        let mut reified = self.0.get(shape.id).into_iter().flatten();
        reified.any(|reified| {
            let name = v::local(reified.predicate);
            let deactivated = shape.graph.objects(reified.reifier, v::DEACTIVATED).next();
            name.is_some_and(|name| v::NO_CONSTRAINTS.contains(&name)) && deactivated.is_some()
        })
    }
}
