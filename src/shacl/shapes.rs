use super::{Shape, ShapeError, ShapeIndex, ShapesGraph, reader::Reader};

/// All shapes of a shapes graph that are not deactivated.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shapes {
    // bounded: by the statements of the shapes graph.
    pub(super) shapes: Vec<Shape>,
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
    /// The shape at a place that one of these shapes refers to.
    ///
    /// # Panics
    /// The place comes from other shapes and does not exist here.
    #[must_use]
    pub fn get(&self, index: ShapeIndex) -> &Shape {
        &self.shapes[index.0]
    }
}
