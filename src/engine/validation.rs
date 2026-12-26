//! Checks what is stated in each graph of a run against shapes (ADR 0025).
use super::store::{
    EncodedTerm, Graph, Handle,
    validation::{
        Hierarchy, InputShapes, InputShapesError, Links, SeverityCounts, ShapeResult, ShapeResults,
        Unfollowed, Validator,
    },
};
use crate::shacl::{GraphTooLarge, ShapeError, Shapes};
use std::{error::Error, fmt, io, sync::Arc};

/// Why shapes are not used. None of them is, as a report of the others could be taken for all.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ShapesRefusal {
    /// A shape cannot be used.
    Shape(ShapeError),
    /// Too many statements are about shapes.
    TooLarge(GraphTooLarge),
}
impl ShapesRefusal {
    /// The shape and the property that it is about, in N-Triples syntax.
    pub(crate) fn place(&self) -> io::Result<Option<[String; 2]>> {
        match self {
            Self::Shape(error) => {
                let shape = EncodedTerm::text_of(error.shape().id())?;
                Ok(Some([shape, format!("<{}>", error.property())]))
            }
            Self::TooLarge(_) => Ok(None),
        }
    }
}
impl fmt::Display for ShapesRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shape(error) => error.fmt(f),
            Self::TooLarge(error) => error.fmt(f),
        }
    }
}
impl Error for ShapesRefusal {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Shape(error) => Some(error),
            Self::TooLarge(error) => Some(error),
        }
    }
}
/// Why there are no shapes to check with.
#[derive(Debug)]
pub(crate) enum ShapesFailure {
    Refused(ShapesRefusal),
    Storage(io::Error),
}
impl From<InputShapesError> for ShapesFailure {
    fn from(error: InputShapesError) -> Self {
        match error {
            InputShapesError::Storage(error) => Self::Storage(error),
            InputShapesError::TooLarge(error) => Self::Refused(ShapesRefusal::TooLarge(error)),
        }
    }
}
impl From<io::Error> for ShapesFailure {
    fn from(error: io::Error) -> Self {
        Self::Storage(error)
    }
}
impl From<ShapeError> for ShapesFailure {
    fn from(error: ShapeError) -> Self {
        Self::Refused(ShapesRefusal::Shape(error))
    }
}
impl fmt::Display for ShapesFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(refusal) => write!(f, "the shapes cannot be used: {refusal}"),
            Self::Storage(error) => error.fmt(f),
        }
    }
}
impl Error for ShapesFailure {}

/// Shapes that are apart from the data.
pub(crate) struct ShapesApart {
    pub shapes: Arc<Shapes>,
    /// The imports that the files ask for.
    pub unfollowed: Vec<Unfollowed>,
}
impl ShapesApart {
    /// Read them from a store that has nothing else.
    pub async fn read(storage: &Handle) -> Result<Self, ShapesFailure> {
        let shapes = Arc::new(Shapes::read(&storage.only_shapes().await?)?);
        Ok(Self {
            shapes,
            unfollowed: storage.imports().await?,
        })
    }
}

/// Checks the graphs of a run, one by one.
pub(crate) struct Validation {
    storage: Handle,
    shapes: usize,
    validator: Validator,
    links: Links,
    unfollowed: Vec<Unfollowed>,
    graphs: u64,
}
impl Validation {
    /// Check with these shapes. Everything is loaded.
    pub async fn with(storage: Handle, apart: ShapesApart) -> io::Result<Option<Self>> {
        let ShapesApart { shapes, unfollowed } = apart;
        let links = Links::new(&storage, false).await?;
        Self::new(storage, shapes, Hierarchy::default(), links, unfollowed).await
    }
    /// Check with the shapes that the input has. `None` if it has none. Its imports are for the
    /// report of the shapes, unless the rules report them.
    pub async fn of_input(
        storage: Handle,
        with_imports: bool,
    ) -> Result<Option<Self>, ShapesFailure> {
        let InputShapes { graph, hierarchy } = storage.input_shapes().await?;
        let shapes = Arc::new(Shapes::read(&graph)?);
        let links = Links::new(&storage, with_imports).await?;
        Ok(Self::new(storage, shapes, hierarchy, links, Vec::new()).await?)
    }
    async fn new(
        storage: Handle,
        shapes: Arc<Shapes>,
        hierarchy: Hierarchy,
        links: Links,
        unfollowed: Vec<Unfollowed>,
    ) -> io::Result<Option<Self>> {
        if shapes.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            shapes: shapes.len(),
            validator: Validator::new(storage.clone(), shapes, hierarchy).await?,
            storage,
            links,
            unfollowed,
            graphs: 0,
        }))
    }
    /// Check a graph that nothing is derived from yet.
    pub async fn check(&mut self, graph: &mut Graph) -> io::Result<()> {
        self.graphs += 1;
        let statements = graph.stated_view();
        self.links.look(graph.name, &statements).await?;
        self.validator.validate(graph.name, &statements).await
    }
    /// What was found. Shapes can require a node that no graph has, so an input without
    /// graphs is one empty graph.
    pub async fn finish(mut self) -> io::Result<Validated> {
        if self.graphs == 0 {
            let mut empty = self.storage.empty_graph();
            self.check(&mut empty).await?;
        }
        let results = self.validator.finish().await?;
        let (counts, first) = results.overview().await?;
        let mut unfollowed = self.unfollowed;
        unfollowed.extend(self.links.finish(&self.storage).await?);
        Ok(Validated {
            shapes: self.shapes,
            results,
            counts,
            first,
            unfollowed,
        })
    }
}
/// What a validation found.
pub(crate) struct Validated {
    /// How many shapes were used.
    pub shapes: usize,
    pub results: ShapeResults,
    pub counts: SeverityCounts,
    /// The results to show.
    // bounded: `FirstFindings::COUNT`.
    pub first: Vec<ShapeResult>,
    /// Links to other shapes.
    // bounded: one for each property and source.
    pub unfollowed: Vec<Unfollowed>,
}
/// What a run has to say about shapes.
pub(crate) enum ShapesOutcome {
    /// There are none.
    None,
    /// Those of the input cannot be used, and the run went on without them.
    Refused(ShapesRefusal),
    Checked(Box<Validated>),
}
impl ShapesOutcome {
    pub const fn has_shapes(&self) -> bool {
        !matches!(self, Self::None)
    }
    pub const fn conforms(&self) -> bool {
        match self {
            Self::None => true,
            Self::Refused(_) => false,
            Self::Checked(validated) => validated.counts.conforms(),
        }
    }
    pub const fn violations(&self) -> bool {
        matches!(self, Self::Checked(validated) if validated.counts.violations > 0)
    }
}
