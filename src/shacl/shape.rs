use super::{Count, pattern::TextPattern};
use iri_rfc3987::Iri;
use rdf_structural_model::{Literal, Term};
use shacl_structural_model::{Component, Severity, ShaclPath};
use std::convert::Infallible;

/// A constraint of a shape. The flags of a pattern are part of [`TextPattern`].
pub type Constraint = Component<Term, Count, Infallible, TextPattern>;

/// The place of a shape in [`Shapes`](super::Shapes).
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ShapeIndex(pub(super) usize);
#[cfg(feature = "engine")]
impl ShapeIndex {
    pub(crate) const fn place(self) -> usize {
        self.0
    }
}

/// Which nodes a shape is for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ShapeTarget {
    /// This node, whether the data mentions it or not.
    Node(Term),
    /// The instances of a class and its subclasses.
    Class(Iri<String>),
    /// What has this property.
    SubjectsOf(Iri<String>),
    /// The values of this property.
    ObjectsOf(Iri<String>),
}

/// A shape that takes part in the validation.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub(super) id: Term,
    pub(super) path: Option<ShaclPath>,
    // bounded: by the statements of the shapes graph, as all below.
    pub(super) targets: Vec<ShapeTarget>,
    pub(super) constraints: Vec<Constraint>,
    pub(super) properties: Vec<ShapeIndex>,
    pub(super) severity: Severity,
    pub(super) messages: Vec<Literal>,
}
impl Shape {
    /// Its name, which is a blank node for most property shapes.
    #[must_use]
    pub const fn id(&self) -> &Term {
        &self.id
    }
    /// The path of a property shape. A node shape has none.
    #[must_use]
    pub const fn path(&self) -> Option<&ShaclPath> {
        self.path.as_ref()
    }
    /// What it is for. It may have no targets and be used by another shape.
    #[must_use]
    pub fn targets(&self) -> &[ShapeTarget] {
        &self.targets
    }
    /// Its constraints.
    #[must_use]
    pub fn constraints(&self) -> &[Constraint] {
        &self.constraints
    }
    /// The property shapes that each of its value nodes is checked with.
    #[must_use]
    pub fn properties(&self) -> &[ShapeIndex] {
        &self.properties
    }
    /// The severity of its results.
    #[must_use]
    pub const fn severity(&self) -> &Severity {
        &self.severity
    }
    /// The messages of its results. Without any, the validator words one.
    #[must_use]
    pub fn messages(&self) -> &[Literal] {
        &self.messages
    }
}
