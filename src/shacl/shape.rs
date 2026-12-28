use super::{Count, annotation::Annotation, pattern::TextPattern};
#[cfg(feature = "engine")]
use super::{rules::CalculatedValues, sparql::QueryConstraint};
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
#[non_exhaustive]
pub enum ShapeTarget {
    /// This node, whether the data mentions it or not.
    Node(Term),
    /// The instances of a class and its subclasses.
    Class(Iri<String>),
    /// What has this property.
    SubjectsOf(Iri<String>),
    /// The values of this property.
    ObjectsOf(Iri<String>),
    /// Every node of the data that conforms to a shape. `None` for a deactivated one, which every
    /// node conforms to.
    Where(Option<ShapeIndex>),
}

/// The shapes that a constraint refers to. `None` for a deactivated one, which every node conforms
/// to.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Nested {
    // bounded: by the statements of the shapes graph, as is the other one.
    pub(super) members: Vec<Option<ShapeIndex>>,
    pub(super) siblings: Vec<Option<ShapeIndex>>,
}
impl Nested {
    /// Those that the constraint names, in its order.
    #[must_use]
    pub fn members(&self) -> &[Option<ShapeIndex>] {
        &self.members
    }
    /// Those that a value of a qualified shape must not conform to.
    #[must_use]
    pub fn siblings(&self) -> &[Option<ShapeIndex>] {
        &self.siblings
    }
}

/// A shape that takes part in the validation.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub(super) id: Term,
    pub(super) path: Option<ShaclPath>,
    // bounded: by the statements of the shapes graph, as all below.
    pub(super) targets: Vec<ShapeTarget>,
    pub(super) conditions: Vec<ShapeIndex>,
    pub(super) constraints: Vec<Constraint>,
    /// At the places of the constraints.
    pub(super) nested: Vec<Nested>,
    pub(super) annotations: Vec<Annotation>,
    pub(super) properties: Vec<ShapeIndex>,
    #[cfg(feature = "engine")]
    pub(super) queries: Vec<QueryConstraint>,
    #[cfg(feature = "engine")]
    pub(super) calculated: Option<CalculatedValues>,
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
    /// The shapes that a focus node has to conform to. The shape is not used for any other.
    #[must_use]
    pub fn conditions(&self) -> &[ShapeIndex] {
        &self.conditions
    }
    /// Its constraints.
    #[must_use]
    pub fn constraints(&self) -> &[Constraint] {
        &self.constraints
    }
    /// Its constraints that are SPARQL queries. Their places come after those of the others.
    #[cfg(feature = "engine")]
    pub(crate) fn queries(&self) -> &[QueryConstraint] {
        &self.queries
    }
    /// The values that it adds to those of the data.
    #[cfg(feature = "engine")]
    pub(crate) const fn calculated(&self) -> Option<&CalculatedValues> {
        self.calculated.as_ref()
    }
    /// The query at a place, if it is not that of another constraint.
    #[cfg(feature = "engine")]
    pub(crate) fn query_at(&self, place: usize) -> Option<&QueryConstraint> {
        self.queries.get(place.checked_sub(self.constraints.len())?)
    }
    /// The shapes that its constraints refer to, at the places of these.
    #[must_use]
    pub fn nested(&self) -> &[Nested] {
        &self.nested
    }
    /// The path whose values a constraint compares with those of the shape.
    #[cfg(feature = "engine")]
    pub(crate) fn other_path(constraint: &Constraint) -> Option<&ShaclPath> {
        match constraint {
            Component::Equals(path)
            | Component::SubsetOf(path)
            | Component::Disjoint(path)
            | Component::LessThan(path)
            | Component::LessThanOrEquals(path) => Some(path),
            _ => None,
        }
    }
    #[cfg(feature = "engine")]
    pub(crate) fn other_paths(&self) -> impl Iterator<Item = &ShaclPath> {
        self.constraints.iter().filter_map(Self::other_path)
    }
    /// The shapes that say which nodes it is for.
    pub(crate) fn conforming(&self) -> impl Iterator<Item = ShapeIndex> {
        let targets = self.targets.iter().filter_map(|target| match target {
            ShapeTarget::Where(shape) => *shape,
            _ => None,
        });
        self.conditions.iter().copied().chain(targets)
    }
    /// Every shape that it refers to, sometimes twice.
    pub(crate) fn references(&self) -> impl Iterator<Item = ShapeIndex> {
        let nested = self.nested.iter();
        let nested = nested.flat_map(|nested| nested.members.iter().chain(&nested.siblings));
        let properties = self.properties.iter().copied();
        properties
            .chain(nested.flatten().copied())
            .chain(self.conforming())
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
    /// The severity of the results of the constraint at a place, which can have its own.
    ///
    /// # Panics
    /// There is no constraint at this place.
    #[must_use]
    pub fn severity_of(&self, constraint: usize) -> &Severity {
        #[cfg(feature = "engine")]
        if let Some(query) = self.query_at(constraint) {
            return query.severity.as_ref().unwrap_or(&self.severity);
        }
        let severity = self.annotations[constraint].severity.as_ref();
        severity.unwrap_or(&self.severity)
    }
    /// The messages of the results of the constraint at a place, which can have its own.
    ///
    /// # Panics
    /// There is no constraint at this place.
    #[must_use]
    pub fn messages_of(&self, constraint: usize) -> &[Literal] {
        match &self.annotations[constraint].messages[..] {
            [] => &self.messages,
            messages => messages,
        }
    }
    /// The messages of its results. Without any, the validator words one.
    #[must_use]
    pub fn messages(&self) -> &[Literal] {
        &self.messages
    }
}
