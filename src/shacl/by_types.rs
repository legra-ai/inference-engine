//! The properties that `sh:closed sh:ByTypes` allows for the instances of each class.
use super::{ShapesGraph, discovery::Kinds, vocabulary as v};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use std::collections::HashMap;

/// A class or a shape, with the properties of its own property shapes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Allowing {
    pub id: Term,
    // bounded: by the statements of the shapes graph, as is the other one.
    pub properties: Vec<Iri<String>>,
    /// The places of those whose properties it allows, too: the classes above it, the shapes for
    /// its instances, and the shapes that it refers to with `sh:node`.
    pub more: Vec<usize>,
}
/// All classes and shapes, unless no shape is closed by types.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ByTypes(
    // bounded: by the statements of the shapes graph.
    pub Vec<Allowing>,
);
impl ShapesGraph {
    /// Whether any shape is closed by the types of a node.
    pub(super) fn closes_by_types(&self) -> bool {
        let mut closing = self.subjects().flat_map(|id| self.objects(id, v::CLOSED));
        closing.any(|value| v::is(value, v::BY_TYPES))
    }
}
impl ByTypes {
    pub(super) fn new(graph: &ShapesGraph, kinds: &Kinds<'_>) -> Self {
        if !graph.closes_by_types() {
            return Self::default();
        }
        // bounded: by the statements of the shapes graph, as is the other one.
        let places: HashMap<_, _> = graph.subjects().zip(0..).collect();
        let mut targeting: HashMap<&Term, Vec<usize>> = HashMap::new();
        for (shape, place) in &places {
            for class in graph.objects(shape, v::TARGET_CLASS) {
                targeting.entry(class).or_default().push(*place);
            }
        }
        let allowing = graph.subjects().map(|id| {
            let shapes = graph.objects(id, v::PROPERTY);
            let paths = shapes.flat_map(|shape| graph.objects(shape, v::PATH));
            let properties = paths.filter_map(|path| match path {
                Term::Iri(iri) => Some(iri.clone()),
                _ => None,
            });
            let mut more = Vec::new();
            if kinds.classes.has(id) {
                let above = graph.objects(id, v::SUBCLASS);
                more.extend(above.filter_map(|class| places.get(class)));
                more.extend(targeting.get(id).into_iter().flatten());
            }
            if kinds.node_shapes.has(id) {
                let shapes = graph.objects(id, v::NODE);
                more.extend(shapes.filter_map(|shape| places.get(shape)));
            }
            Allowing {
                id: id.clone(),
                properties: properties.collect(),
                more,
            }
        });
        Self(allowing.collect())
    }
}
