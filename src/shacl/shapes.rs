#[cfg(feature = "engine")]
use super::{
    DisallowedSeverities, ShapeProblem,
    rules::CalculatedNodes,
    sparql::{Ignored, QueryKind},
    undescribed::Incomplete,
};
use super::{
    Entailment, Shape, ShapeError, ShapeIndex, ShapesGraph, by_types::ByTypes, reader::Reader,
};
#[cfg(feature = "engine")]
use crate::engine::PreparedQuery;
use iri_rfc3987::Iri;
use std::collections::BTreeMap;

/// All shapes of a shapes graph that are not deactivated.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shapes {
    // bounded: by the statements of the shapes graph.
    pub(super) shapes: Vec<Shape>,
    pub(super) hierarchy: Vec<[Iri<String>; 2]>,
    pub(super) by_types: ByTypes,
    /// Each once.
    // bounded: by the kinds of entailment.
    pub(super) entailments: Vec<Entailment>,
    /// Shapes with a term that is not supported yet, by their places, and those that refer to
    /// them. Only the data and expressions can ask for them.
    // bounded: by the statements of the shapes graph, as is the other one.
    pub(super) unsupported: BTreeMap<usize, ShapeError>,
    /// What the shapes graph has without an effect.
    #[cfg(feature = "engine")]
    pub(super) ignored: Vec<Ignored>,
    /// The names of the shapes that are deactivated.
    // bounded: by the statements of the shapes graph.
    #[cfg(feature = "engine")]
    pub(super) deactivated: Vec<Iri<String>>,
    /// The shapes that no node can be checked with, by their places.
    #[cfg(feature = "engine")]
    pub(super) incomplete: Incomplete,
    /// The severities of the results that make a node not conform.
    #[cfg(feature = "engine")]
    pub(super) disallowed: DisallowedSeverities,
}
impl Shapes {
    /// Find the shapes of a graph, and check them.
    ///
    /// # Errors
    /// The first shape that is not well-formed, or refers to itself, or takes part and has a
    /// construct that is not supported yet. A shape takes part if it has a target, or if one
    /// that takes part refers to it. For others see [`Self::unsupported`].
    ///
    /// With the feature `engine`, a value of `sh:property` about which the graph says nothing is
    /// no error here. It is one once a node has to be checked with the shape.
    pub fn read(graph: &ShapesGraph) -> Result<Self, ShapeError> {
        let shapes = Reader::new(graph)?.read()?;
        #[cfg(feature = "engine")]
        shapes.check_queries()?;
        Ok(shapes)
    }
    /// Whether all queries of the shapes can run.
    #[cfg(feature = "engine")]
    pub(super) fn check_queries(&self) -> Result<(), ShapeError> {
        for shape in &self.shapes {
            for query in shape.queries() {
                for one in query.body.queries() {
                    let Err(refused) = PreparedQuery::new(one, &query.prebound) else {
                        continue;
                    };
                    // An expression is no text, and has no lines.
                    let reason = match query.body.kind().of_expression() {
                        Some(_) => refused.construct.to_string(),
                        None => refused.to_string(),
                    };
                    return Err(query.error(shape, ShapeProblem::UnsupportedQuery(reason)));
                }
            }
            for (property, nodes) in shape.calculated().into_iter().flat_map(|all| all.all()) {
                let prebound = CalculatedNodes::prebound();
                for query in nodes.queries() {
                    if let Err(refused) = PreparedQuery::new(query, &prebound) {
                        // An expression is no text, and has no lines.
                        let reason = refused.construct.to_string();
                        let problem = ShapeProblem::UnsupportedQuery(reason);
                        return Err(ShapeError::of_shape(shape, property, problem));
                    }
                }
            }
        }
        Ok(())
    }
    /// What the shapes graph wants to be inferred before its shapes are used.
    #[must_use]
    pub fn entailments(&self) -> &[Entailment] {
        &self.entailments
    }
    /// Shapes that cannot be used yet, and why. None of them has a target, so that only
    /// `sh:shape` in the data and `sh:nodeByExpression` can ask for them. A validation in which
    /// one does fails.
    pub fn unsupported(&self) -> impl Iterator<Item = &ShapeError> {
        self.unsupported.values()
    }
    /// How many there are.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.shapes.len()
    }
    /// Whether there are none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.shapes.is_empty()
    }
    /// All of them, in the order of the graph.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Shape> {
        self.shapes.iter()
    }
    /// Each class that the shapes graph calls a subclass, with the class above it. They count
    /// in addition to those of the data.
    #[must_use]
    pub fn hierarchy(&self) -> &[[Iri<String>; 2]] {
        &self.hierarchy
    }
    /// The same shapes for a run in which other severities make a node not conform.
    #[cfg(feature = "engine")]
    pub(crate) fn disallowing(self, disallowed: DisallowedSeverities) -> Self {
        Self { disallowed, ..self }
    }
    /// The places of the shapes that cannot be used.
    #[cfg(feature = "engine")]
    pub(crate) fn unsupported_places(&self) -> impl Iterator<Item = usize> {
        self.unsupported.keys().copied()
    }
    /// Why the shape at a place cannot be used.
    #[cfg(feature = "engine")]
    pub(crate) fn unsupported_at(&self, place: usize) -> ShapeError {
        self.unsupported[&place].clone()
    }
    /// The places of the shapes that no node can be checked with.
    #[cfg(feature = "engine")]
    pub(crate) fn incomplete_places(&self) -> impl Iterator<Item = usize> {
        self.incomplete.keys().copied()
    }
    /// Why this node cannot be checked with the shape at a place.
    #[cfg(feature = "engine")]
    pub(crate) fn incomplete_at(&self, place: usize, node: String) -> ShapeError {
        let (owner, missing) = &self.incomplete[&place];
        ShapeError::of_undescribed(&self.shapes[*owner], missing.clone(), node)
    }
    /// The severities of the results that make a node not conform.
    #[cfg(feature = "engine")]
    pub(crate) const fn disallowed(&self) -> &DisallowedSeverities {
        &self.disallowed
    }
    /// The one at a place.
    #[cfg(feature = "engine")]
    pub(crate) fn at(&self, place: usize) -> &Shape {
        &self.shapes[place]
    }
    /// What the shapes graph has without an effect.
    #[cfg(feature = "engine")]
    pub(crate) fn ignored(&self) -> &[Ignored] {
        &self.ignored
    }
    /// The names of the shapes that are deactivated, to which every node conforms.
    #[cfg(feature = "engine")]
    pub(crate) fn deactivated(&self) -> &[Iri<String>] {
        &self.deactivated
    }
    /// Whether an expression says which shapes a node has to conform to.
    #[cfg(feature = "engine")]
    pub(crate) fn calculate_shapes(&self) -> bool {
        let mut queries = self.shapes.iter().flat_map(Shape::queries);
        queries.any(|query| query.body.kind() == QueryKind::NodeShapes)
    }
    /// What the types of a node allow, for the shapes that are closed by them.
    #[cfg(feature = "engine")]
    pub(crate) const fn by_types(&self) -> &ByTypes {
        &self.by_types
    }
    /// The shape at a place that one of these shapes refers to.
    ///
    /// # Panics
    /// The place comes from other shapes and does not exist here.
    #[must_use]
    pub fn get(&self, index: ShapeIndex) -> &Shape {
        &self.shapes[index.0]
    }
}
