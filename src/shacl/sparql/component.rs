//! Constraint components that a shapes graph declares.
use super::QueryKind;
use crate::shacl::{
    ShapeError, ShapesGraph, declared_parameter::DeclaredParameter, discovery::Kinds, error::Role,
    values::Values, vocabulary as v,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::collections::{HashMap, HashSet};

/// A component that a shape uses.
pub(super) struct CustomComponent<'g> {
    pub iri: &'g Iri<String>,
    pub values: Values<'g>,
    // bounded: by the statements of the component.
    pub parameters: Vec<DeclaredParameter<'g>>,
}
impl<'g> CustomComponent<'g> {
    /// The query for shapes of one kind: the most special one that there is.
    pub fn validator(&self, is_property: bool) -> Option<(Values<'g>, QueryKind)> {
        let special = match is_property {
            true => v::PROPERTY_VALIDATOR,
            false => v::NODE_VALIDATOR,
        };
        let ways = [
            (special, v::SELECT, QueryKind::Solutions),
            (v::VALIDATOR, v::ASK, QueryKind::Values),
        ];
        ways.into_iter().find_map(|(property, query, kind)| {
            // Those in other languages, such as JavaScript, are none.
            let has_query = |id: &&Term| self.values.graph.objects(id, query).next().is_some();
            let id = self.values.all(property).find(has_query)?;
            let role = Role::Validator;
            Some((
                Values {
                    id,
                    role,
                    ..self.values
                },
                kind,
            ))
        })
    }
}
/// The components by the properties that use them.
pub(super) struct Components<'g> {
    graph: &'g ShapesGraph,
    // bounded: by the statements of the shapes graph.
    by_parameter: HashMap<&'g str, Vec<&'g Term>>,
}
impl<'g> Components<'g> {
    pub fn new(graph: &'g ShapesGraph, kinds: &Kinds<'g>) -> Self {
        let mut by_parameter: HashMap<_, Vec<_>> = HashMap::new();
        for id in graph.subjects().filter(|id| kinds.components.has(id)) {
            // The vocabulary of SHACL describes its own ones, which need no query.
            let Term::Iri(iri) = id else { continue };
            if v::local(iri.as_str()).is_some() {
                continue;
            }
            for parameter in graph.objects(id, v::PARAMETER) {
                for path in graph.objects(parameter, v::PATH) {
                    if let Term::Iri(path) = path {
                        by_parameter.entry(path.as_str()).or_default().push(id);
                    }
                }
            }
        }
        Self {
            graph,
            by_parameter,
        }
    }
    /// Those that a shape has a parameter of. They are only checked if one uses them.
    pub fn of(&self, shape: Values<'g>) -> Result<Vec<CustomComponent<'g>>, ShapeError> {
        let properties = self.graph.about(shape.id).iter();
        let used = properties.filter_map(|(property, _)| self.by_parameter.get(property.as_str()));
        // bounded: by the statements of the shapes graph.
        let mut seen = HashSet::new();
        let used = used.flatten().filter(|id| seen.insert(**id));
        let used = used.filter_map(|id| match id {
            Term::Iri(iri) => Some((iri, *id)),
            _ => None,
        });
        let used = used.map(|(iri, id)| {
            let values = Values {
                graph: self.graph,
                id,
                role: Role::Component,
            };
            Ok(CustomComponent {
                iri,
                values,
                parameters: DeclaredParameter::all(values)?,
            })
        });
        used.collect()
    }
}
