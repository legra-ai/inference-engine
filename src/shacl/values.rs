//! The values of the properties of one shape, with the kinds that SHACL requires.
use super::{Count, IllFormed, ShapeError, ShapeName, ShapeProblem, ShapesGraph, vocabulary as v};
use iri_rfc3987::Iri;
use rdf_structural_model::{Literal, Term};
use std::collections::HashSet;

/// One node of the shapes graph that is read as a shape.
#[derive(Clone, Copy)]
pub(super) struct Values<'g> {
    pub graph: &'g ShapesGraph,
    pub id: &'g Term,
}
impl<'g> Values<'g> {
    pub fn name(self) -> ShapeName {
        let path = self.all(v::PATH).find_map(|path| match path {
            Term::Iri(iri) => Some(iri.clone()),
            _ => None,
        });
        ShapeName::new(self.id.clone(), path)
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
    /// The text of a literal with exactly this datatype.
    fn typed(self, value: &'g Term, datatype: &str) -> Option<&'g str> {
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
    pub fn boolean(self, property: &str, value: &'g Term) -> Result<bool, ShapeError> {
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
