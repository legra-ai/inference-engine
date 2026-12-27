//! The values of the properties of one shape, with the kinds that SHACL requires.
use super::{
    Count, IllFormed, OrderedValue, ShapeError, ShapeName, ShapeProblem, ShapesGraph,
    error::{Hint, Role},
    vocabulary as v,
};
use iri_rfc3987::Iri;
use rdf_structural_model::{Literal, Term};
use shacl_structural_model::Severity;
use std::collections::HashSet;

/// One node of the shapes graph that is read as a shape.
#[derive(Clone, Copy)]
pub(super) struct Values<'g> {
    pub graph: &'g ShapesGraph,
    pub id: &'g Term,
    pub role: Role,
}
/// Whether something is in use.
#[derive(Clone, Copy)]
pub(super) enum Switch<'t> {
    On,
    Off,
    /// This node expression says for each focus node whether it is out of use.
    Given(&'t Term),
}
impl<'g> Values<'g> {
    pub fn name(self) -> ShapeName {
        let iri = |term: &Term| match term {
            Term::Iri(iri) => Some(iri.clone()),
            _ => None,
        };
        let property = |id| self.graph.objects(id, v::PATH).find_map(iri);
        let owner = |properties: &[&str]| {
            let mut subjects = self.graph.subjects();
            subjects.find(|subject| {
                let mut owned = properties.iter();
                owned.any(|property| {
                    self.graph
                        .objects(subject, property)
                        .any(|id| id == self.id)
                })
            })
        };
        let hint = match self.role {
            Role::Shape => property(self.id).map(Hint::Property),
            Role::Rule => owner(&[v::RULE]).and_then(iri).map(Hint::Shape),
            Role::Constraint => {
                let shape = owner(&[v::SPARQL]);
                shape.and_then(|shape| Hint::of_shape(shape, property(shape).as_ref()))
            }
            Role::Validator => {
                let component = owner(&[v::VALIDATOR, v::NODE_VALIDATOR, v::PROPERTY_VALIDATOR]);
                component.and_then(iri).map(Hint::Component)
            }
            _ => None,
        };
        ShapeName::new(self.role, self.id.clone(), hint)
    }
    pub fn error(self, property: &str, problem: ShapeProblem) -> ShapeError {
        let property = Iri::parse_owned(property.to_owned());
        let property = property.expect("the property comes from a graph or a vocabulary");
        ShapeError::new(self.name(), property, problem)
    }
    pub fn ill_formed(self, property: &str, reason: IllFormed) -> ShapeError {
        self.error(property, ShapeProblem::IllFormed(reason))
    }
    pub fn all<'p>(self, property: &'p str) -> impl Iterator<Item = &'g Term> + use<'g, 'p> {
        self.graph.objects(self.id, property)
    }
    /// The value of a property that can have only one.
    pub fn one(self, property: &str) -> Result<Option<&'g Term>, ShapeError> {
        let mut all = self.all(property);
        let first = all.next();
        if all.next().is_some() {
            return Err(self.ill_formed(property, IllFormed::SeveralValues));
        }
        Ok(first)
    }
    pub fn iri(self, property: &str, value: &Term) -> Result<Iri<String>, ShapeError> {
        match value {
            Term::Iri(iri) => Ok(iri.clone()),
            _ => Err(self.ill_formed(property, IllFormed::NoIri)),
        }
    }
    pub fn literal(self, property: &str, value: &'g Term) -> Result<&'g Literal, ShapeError> {
        match value {
            Term::Literal(literal) => Ok(literal),
            _ => Err(self.ill_formed(property, IllFormed::NoLiteral)),
        }
    }
    /// The value of a property that is there exactly once.
    pub fn required(self, property: &str) -> Result<&'g Term, ShapeError> {
        let value = self.one(property)?;
        value.ok_or_else(|| self.ill_formed(property, IllFormed::Missing))
    }
    /// Whether the rule or template is out of use, or the shape for rules.
    pub fn deactivated(self) -> Result<bool, ShapeError> {
        match self.switch()? {
            Switch::On => Ok(false),
            Switch::Off => Ok(true),
            Switch::Given(_) => Err(self.error(v::DEACTIVATED, ShapeProblem::Unsupported)),
        }
    }
    /// What the node says about being out of use.
    pub fn switch(self) -> Result<Switch<'g>, ShapeError> {
        let value = self.one(v::DEACTIVATED)?;
        value.map_or(Ok(Switch::On), |value| self.switch_of(value))
    }
    /// What a value of `sh:deactivated` says.
    pub fn switch_of<'t>(self, value: &'t Term) -> Result<Switch<'t>, ShapeError> {
        match value {
            Term::BlankNode(_) if cfg!(feature = "engine") => Ok(Switch::Given(value)),
            Term::BlankNode(_) => Err(self.error(v::DEACTIVATED, ShapeProblem::Unsupported)),
            _ if self.boolean(v::DEACTIVATED, value)? => Ok(Switch::Off),
            _ => Ok(Switch::On),
        }
    }
    pub fn severity(self, value: &Term) -> Result<Severity, ShapeError> {
        let iri = self.iri(v::SEVERITY, value)?;
        Severity::from_iri(iri.as_str()).map_err(|_| self.ill_formed(v::SEVERITY, IllFormed::NoIri))
    }
    pub fn messages<'m>(
        self,
        messages: impl Iterator<Item = &'m Term>,
    ) -> Result<Vec<Literal>, ShapeError> {
        let messages = messages.map(|message| {
            let error = || self.ill_formed(v::MESSAGE, IllFormed::NotA("text"));
            let Term::Literal(text) = message else {
                return Err(error());
            };
            let known = v::TEXTS.contains(&text.metadata().datatype().as_str());
            known.then(|| text.clone()).ok_or_else(error)
        });
        messages.collect()
    }
    /// The number of a layer, or an order.
    pub fn number(self, property: &str) -> Result<Option<OrderedValue>, ShapeError> {
        let Some(value) = self.one(property)? else {
            return Ok(None);
        };
        let error = || self.ill_formed(property, IllFormed::NotA("xsd:integer or xsd:decimal"));
        let Term::Literal(number) = value else {
            return Err(error());
        };
        let known = [v::XSD_INTEGER, v::XSD_DECIMAL];
        if !known.contains(&number.metadata().datatype().as_str()) {
            return Err(error());
        }
        OrderedValue::of(&number.as_ref())
            .map(Some)
            .ok_or_else(error)
    }
    /// The text of a literal with exactly this datatype.
    pub fn typed(self, value: &'g Term, datatype: &str) -> Option<&'g str> {
        match value {
            Term::Literal(literal) if literal.metadata().datatype().as_str() == datatype => {
                Some(literal.lexical())
            }
            _ => None,
        }
    }
    pub fn string(self, property: &str) -> Result<Option<&'g str>, ShapeError> {
        let Some(value) = self.one(property)? else {
            return Ok(None);
        };
        let text = self.typed(value, v::XSD_STRING);
        text.map(Some)
            .ok_or_else(|| self.ill_formed(property, IllFormed::NotA("xsd:string")))
    }
    pub fn count(self, property: &str) -> Result<Option<Count>, ShapeError> {
        let Some(value) = self.one(property)? else {
            return Ok(None);
        };
        let count = self.typed(value, v::XSD_INTEGER).and_then(Count::parse);
        count
            .map(Some)
            .ok_or_else(|| self.ill_formed(property, IllFormed::NotA("xsd:integer")))
    }
    pub fn boolean(self, property: &str, value: &Term) -> Result<bool, ShapeError> {
        match self.typed(value, v::XSD_BOOLEAN).map(str::trim) {
            Some("true" | "1") => Ok(true),
            Some("false" | "0") => Ok(false),
            _ => Err(self.ill_formed(property, IllFormed::NotA("xsd:boolean"))),
        }
    }
    /// The members of a list, each node of which has one member and one rest.
    pub fn list(self, property: &str, head: &'g Term) -> Result<Vec<&'g Term>, ShapeError> {
        let error = || self.ill_formed(property, IllFormed::NoList);
        // bounded: by the statements of the shapes graph, as is the set.
        let mut members = Vec::new();
        let mut seen = HashSet::new();
        let mut node = head;
        while !v::is(node, v::NIL) {
            let mut first = self.graph.objects(node, v::FIRST);
            let mut rest = self.graph.objects(node, v::REST);
            let pair = (first.next(), first.next(), rest.next(), rest.next());
            let (Some(member), None, Some(next), None) = pair else {
                return Err(error());
            };
            if !seen.insert(node) {
                return Err(error());
            }
            members.push(member);
            node = next;
        }
        let mut about = self.graph.about(node).iter();
        if about.any(|(known, _)| [v::FIRST, v::REST].contains(&known.as_str())) {
            return Err(error());
        }
        Ok(members)
    }
}
