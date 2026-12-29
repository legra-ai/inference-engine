use super::{Select, Value};
use crate::sparql_syntax::{BASE_GRAPH, Position, TermPattern, TriplesItem, Variable};
use iri_rfc3987::Iri;

/// What stands between two braces.
// bounded: as everything here, by a text of limited length.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Group {
    pub elements: Vec<Element>,
}

/// One part of a group.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Element {
    pub position: Position,
    pub kind: ElementKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ElementKind {
    /// Triples and paths that stand together. A `FILTER` between them does not separate them.
    Triples(Vec<TriplesItem>),
    /// `FILTER`, which applies to the whole group.
    Filter(Value),
    /// `BIND (value AS variable)`
    Bind(Value, Variable),
    /// A group in the group.
    Group(Group),
    /// `{ } UNION { }`, at least two.
    Union(Vec<Group>),
    /// `OPTIONAL { }`
    Optional(Group),
    /// `MINUS { }`
    Minus(Group),
    /// `GRAPH name { }`
    Graph(GraphName, Group),
    /// `VALUES`
    Values(Table),
    /// `{ SELECT ... }`
    Select(Box<Select>),
}

/// The name after `GRAPH`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum GraphName {
    Iri(Iri<String>),
    Variable(Variable),
}
impl GraphName {
    pub fn is_base(&self) -> bool {
        matches!(self, Self::Iri(iri) if iri.as_str() == BASE_GRAPH)
    }
}

/// Solutions that are written out.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Table {
    pub position: Position,
    pub variables: Vec<Variable>,
    /// Each with as many terms as there are variables. `None` is `UNDEF`.
    pub rows: Vec<Vec<Option<TermPattern>>>,
}
