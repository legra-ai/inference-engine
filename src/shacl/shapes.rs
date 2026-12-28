use super::{
    Entailment, Shape, ShapeError, ShapeIndex, ShapesGraph, by_types::ByTypes, reader::Reader,
};
#[cfg(feature = "engine")]
use super::{
    ShapeProblem,
    rules::CalculatedNodes,
    sparql::{Ignored, QueryKind},
};
#[cfg(feature = "engine")]
use crate::engine::PreparedQuery;
use iri_rfc3987::Iri;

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
    /// Constraint components that some shapes seem to use, without an effect.
    // bounded: by the statements of the shapes graph.
    #[cfg(feature = "engine")]
    pub(super) ignored: Vec<Ignored>,
    /// The names of the shapes that are deactivated.
    // bounded: by the statements of the shapes graph.
    #[cfg(feature = "engine")]
    pub(super) deactivated: Vec<Iri<String>>,
}
impl Shapes {
    /// Find the shapes of a graph, and check them.
    ///
    /// # Errors
    /// The first shape that is not well-formed, has a construct that is not supported yet,
    /// or refers to itself.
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
    /// The one at a place.
    #[cfg(feature = "engine")]
    pub(crate) fn at(&self, place: usize) -> &Shape {
        &self.shapes[place]
    }
    /// Constraint components that some shapes seem to use, without an effect.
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
