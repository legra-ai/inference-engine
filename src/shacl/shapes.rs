use super::{
    Entailment, Shape, ShapeError, ShapeIndex, ShapesGraph, by_types::ByTypes, reader::Reader,
};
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
}
impl Shapes {
    /// Find the shapes of a graph, and check them.
    ///
    /// # Errors
    /// The first shape that is not well-formed, has a construct that is not supported yet,
    /// or refers to itself.
    pub fn read(graph: &ShapesGraph) -> Result<Self, ShapeError> {
        Reader::new(graph)?.read()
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
