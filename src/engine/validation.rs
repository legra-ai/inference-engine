//! Checks what is stated in each graph of a run against shapes (ADR 0025).
use super::{
    Seen, ShapesView, ShownTo,
    shacl_rules::{RulesOutcome, RulesWanted, ShaclRules},
    store::{
        EncodedTerm, Graph, Handle, Stated,
        validation::{
            Hierarchy, InputShapes, InputShapesError, Links, SeverityCounts, ShapeResult,
            ShapeResults, Unfollowed, Validator,
        },
    },
};
use crate::shacl::{Entailment, GraphTooLarge, Ignored, ShapeError, Shapes};
use std::{error::Error, fmt, io, sync::Arc};

/// Why shapes or their rules are not used. None of them is, as a report of the others could be
/// taken for all.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ShapesRefusal {
    /// A shape or a rule cannot be used.
    Shape(ShapeError),
    /// Too many statements are about shapes.
    TooLarge(GraphTooLarge),
    /// A rule states this literal, which is not a valid one of its datatype, or too long to tell.
    Literal(String),
    /// The run has rules of SPARQL RL too, and nothing says which come first.
    OtherRules,
    /// The shapes are written for facts that the rules of the run do not infer.
    NotInferred(Entailment),
    /// The shapes are written for inferred facts, and the caller wants them to see only what is
    /// stated.
    NotSeen(Entailment),
}
impl ShapesRefusal {
    /// The shape and the property that it is about, in N-Triples syntax.
    pub(crate) fn place(&self) -> io::Result<Option<[String; 2]>> {
        match self {
            Self::Shape(error) => {
                let shape = EncodedTerm::text_of(error.shape().id())?;
                Ok(Some([shape, format!("<{}>", error.property())]))
            }
            Self::TooLarge(_)
            | Self::Literal(_)
            | Self::OtherRules
            | Self::NotInferred(_)
            | Self::NotSeen(_) => Ok(None),
        }
    }
}
impl fmt::Display for ShapesRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shape(error) => error.fmt(f),
            Self::TooLarge(error) => error.fmt(f),
            Self::Literal(literal) => write!(
                f,
                "a rule states {literal}, which is not a valid literal of its datatype, or too \
                 long to tell"
            ),
            Self::OtherRules => f.write_str(
                "a run cannot have SHACL rules and SPARQL RL rules together, as nothing says \
                 which come first",
            ),
            Self::NotInferred(entailment) => write!(
                f,
                "sh:entailment asks for {entailment}, and the rules of this run are not that"
            ),
            Self::NotSeen(entailment) => write!(
                f,
                "sh:entailment asks for {entailment}, and the shapes are to see only what is stated"
            ),
        }
    }
}
impl Error for ShapesRefusal {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Shape(error) => Some(error),
            Self::TooLarge(error) => Some(error),
            Self::Literal(_) | Self::OtherRules | Self::NotInferred(_) | Self::NotSeen(_) => None,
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
    /// The rules that they have.
    pub rules: Option<ShaclRules>,
    /// The imports that the files ask for.
    pub unfollowed: Vec<Unfollowed>,
}
impl ShapesApart {
    /// Read them from a store that has nothing else.
    pub async fn read(storage: &Handle, wanted: &RulesWanted) -> Result<Self, ShapesFailure> {
        let graph = storage.only_shapes().await?;
        Ok(Self {
            shapes: Arc::new(Shapes::read(&graph)?.disallowing(wanted.disallowed.clone())),
            rules: ShaclRules::read(&graph, Hierarchy::default(), wanted)?,
            unfollowed: storage.imports().await?,
        })
    }
}

/// What the input has of shapes. Its shapes can be good when its rules are not, and the other
/// way round.
pub(crate) struct ShapesOfInput {
    shapes: ShapesInGraphs,
    rules: RulesOfInput,
}
/// The shapes, and the subclasses that count for them in every graph.
pub(crate) struct ShapesInGraphs {
    shapes: Result<Arc<Shapes>, ShapesRefusal>,
    hierarchy: Hierarchy,
}
/// The rules that a run has to apply, or why it cannot.
type RulesOfInput = Result<Option<ShaclRules>, ShapesRefusal>;
impl ShapesOfInput {
    pub fn apart(self) -> (RulesOfInput, ShapesInGraphs) {
        (self.rules, self.shapes)
    }
    /// Everything is loaded, and no graph was handed out yet.
    pub async fn read(storage: &Handle, wanted: &RulesWanted) -> io::Result<Self> {
        let InputShapes { graph, hierarchy } = match storage.input_shapes().await {
            Ok(found) => found,
            Err(InputShapesError::Storage(error)) => return Err(error),
            Err(InputShapesError::TooLarge(error)) => {
                return Ok(Self {
                    shapes: ShapesInGraphs {
                        shapes: Err(ShapesRefusal::TooLarge(error)),
                        hierarchy: Hierarchy::default(),
                    },
                    rules: Ok(None),
                });
            }
        };
        let rules = match ShaclRules::read(&graph, hierarchy.clone(), wanted) {
            Ok(rules) => Ok(rules),
            Err(ShapesFailure::Refused(refusal)) => Err(refusal),
            Err(ShapesFailure::Storage(error)) => return Err(error),
        };
        let shapes = Shapes::read(&graph);
        let shapes = shapes.map(|shapes| shapes.disallowing(wanted.disallowed.clone()));
        Ok(Self {
            shapes: ShapesInGraphs {
                shapes: shapes.map(Arc::new).map_err(ShapesRefusal::Shape),
                hierarchy,
            },
            rules,
        })
    }
}

/// Checks the graphs of a run, one by one.
pub(crate) struct Validation {
    storage: Handle,
    shapes: usize,
    validator: Validator,
    seen: Seen,
    /// The statements of a graph that gets checked once it is closed.
    stated: Option<Stated>,
    links: Links,
    unfollowed: Vec<Unfollowed>,
    /// Constraint components without an effect.
    // bounded: by the shapes.
    ignored: Vec<Ignored>,
    /// Whether the caller gave the shapes, and not the input.
    is_apart: bool,
    graphs: u64,
}
impl Validation {
    /// Check with these shapes. Everything is loaded.
    pub async fn with(
        storage: Handle,
        apart: ShapesApart,
        view: &ShapesView,
        has_program: bool,
    ) -> Result<Option<Self>, ShapesFailure> {
        let ShapesApart {
            shapes, unfollowed, ..
        } = apart;
        let seen = view.of(&shapes, has_program);
        let seen = seen.map_err(ShapesFailure::Refused)?;
        let links = Links::new(&storage, false).await?;
        let hierarchy = Hierarchy::default();
        let all = Self::new(storage, shapes, hierarchy, links, unfollowed, seen).await?;
        Ok(all.map(|all| Self {
            is_apart: true,
            ..all
        }))
    }
    /// Check with the shapes that the input has. `None` if it has none. Its imports are for the
    /// report of the shapes, unless the rules report them.
    pub async fn of_input(
        storage: Handle,
        input: ShapesInGraphs,
        with_imports: bool,
        view: &ShapesView,
        has_program: bool,
    ) -> Result<Option<Self>, ShapesFailure> {
        let shapes = input.shapes.map_err(ShapesFailure::Refused)?;
        let seen = view.of(&shapes, has_program);
        let seen = seen.map_err(ShapesFailure::Refused)?;
        let links = Links::new(&storage, with_imports).await?;
        Ok(Self::new(storage, shapes, input.hierarchy, links, Vec::new(), seen).await?)
    }
    async fn new(
        storage: Handle,
        shapes: Arc<Shapes>,
        hierarchy: Hierarchy,
        links: Links,
        unfollowed: Vec<Unfollowed>,
        seen: Seen,
    ) -> io::Result<Option<Self>> {
        // Without shapes there can still be something to say, such as that one is misspelled.
        if shapes.is_empty() && shapes.ignored().is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            shapes: shapes.len(),
            ignored: shapes.ignored().to_vec(),
            is_apart: false,
            validator: Validator::new(storage.clone(), shapes, hierarchy, seen.basis()).await?,
            seen,
            stated: None,
            storage,
            links,
            unfollowed,
            graphs: 0,
        }))
    }
    /// Whether something is checked, and not only noted.
    #[cfg(feature = "cli")]
    pub const fn has_shapes(&self) -> bool {
        self.shapes > 0
    }
    pub const fn seen(&self) -> Seen {
        self.seen
    }
    /// Whether the shapes see everything that the run infers.
    pub fn sees_all(&self) -> bool {
        self.seen == Seen::Everything
    }
    /// What of the shapes sees everything that the run infers.
    pub fn shown_to(&self) -> ShownTo {
        match self.sees_all() {
            true if self.validator.has_queries() => ShownTo::Queries,
            true => ShownTo::Shapes,
            false => ShownTo::Nobody,
        }
    }
    /// Whether the caller gave the shapes. A run does not go on without these.
    pub const fn is_apart(&self) -> bool {
        self.is_apart
    }
    /// Look at the statements of a graph that gets checked once it is closed.
    pub async fn look(&mut self, graph: &mut Graph) -> io::Result<()> {
        self.stated = Some(graph.stated());
        self.links.look(graph.name, &graph.stated_view()).await
    }
    /// Check a graph from which everything is derived.
    pub async fn check_closed(&mut self, graph: &mut Graph) -> io::Result<()> {
        self.graphs += 1;
        // A graph without statements was not looked at.
        let stated = self.stated.take().unwrap_or_default();
        self.validator.validate_closed(graph, &stated).await
    }
    /// Check a graph that nothing is derived from yet.
    pub async fn check(&mut self, graph: &mut Graph) -> io::Result<()> {
        self.graphs += 1;
        let statements = graph.stated_view();
        self.links.look(graph.name, &statements).await?;
        self.validator.validate(graph, &statements).await
    }
    /// What was found. Shapes can require a node that no graph has, so an input without
    /// graphs is one empty graph.
    ///
    /// # Errors
    /// The storage failed, or a query says that its constraint has no result.
    pub async fn finish(mut self) -> Result<Validated, ShapesFailure> {
        if self.graphs == 0 {
            let mut empty = self.storage.empty_graph();
            self.check(&mut empty).await?;
        }
        let results = self.validator.finish().await??;
        let (counts, first) = results.overview().await?;
        let mut unfollowed = self.unfollowed;
        unfollowed.extend(self.links.finish(&self.storage).await?);
        Ok(Validated {
            shapes: self.shapes,
            seen: self.seen,
            results,
            counts,
            first,
            unfollowed,
            ignored: self.ignored,
        })
    }
}
/// What a validation found.
pub(crate) struct Validated {
    /// How many shapes were used.
    pub shapes: usize,
    /// What they saw.
    pub seen: Seen,
    pub results: ShapeResults,
    pub counts: SeverityCounts,
    /// The results to show.
    // bounded: `FirstFindings::COUNT`.
    pub first: Vec<ShapeResult>,
    /// Links to other shapes.
    // bounded: one for each property and source.
    pub unfollowed: Vec<Unfollowed>,
    /// Constraint components that some shapes seem to use, without an effect.
    // bounded: by the shapes.
    pub ignored: Vec<Ignored>,
}
/// What a run has to say about the shapes graph.
pub(crate) struct ShaclOutcome {
    pub shapes: ShapesOutcome,
    pub rules: RulesOutcome,
}
/// What a run has to say about shapes.
pub(crate) enum ShapesOutcome {
    /// There are none.
    None,
    /// Those of the input cannot be used, and the run went on without them.
    Refused(ShapesRefusal),
    Checked(Box<Validated>),
}
impl ShaclOutcome {
    /// Whether the report has something to say.
    pub const fn is_reported(&self) -> bool {
        !matches!(self.shapes, ShapesOutcome::None)
            || matches!(self.rules, RulesOutcome::Refused(_))
    }
    /// What the shapes saw, if any were used.
    #[cfg(feature = "cli")]
    pub fn seen(&self) -> Option<Seen> {
        match &self.shapes {
            ShapesOutcome::Checked(validated) => Some(validated.seen),
            ShapesOutcome::None | ShapesOutcome::Refused(_) => None,
        }
    }
    /// Whether shapes or rules of the input could not be used.
    pub const fn is_refused(&self) -> bool {
        matches!(self.rules, RulesOutcome::Refused(_))
            || matches!(self.shapes, ShapesOutcome::Refused(_))
    }
    pub const fn violations(&self) -> bool {
        matches!(&self.shapes, ShapesOutcome::Checked(found) if found.counts.violations > 0)
    }
}
