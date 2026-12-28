use crate::sparql_rl::{AggregateAssignment, Assignment, RepeatedPath};
use crate::sparql_syntax::{Expression, Position, TriplePattern, Variable};

/// A `CONSTRUCT` query with only such parts as rules can have.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ConstructQuery {
    pub(in crate::sparql_rl) position: Position,
    /// The template.
    // bounded: written out in one query, as are the other lists here.
    pub(in crate::sparql_rl) head: Vec<TriplePattern>,
    pub(in crate::sparql_rl) pattern: Pattern,
}

/// `{ ... }`
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::sparql_rl) struct Pattern {
    pub parts: Vec<Part>,
}
#[derive(Clone, Debug, PartialEq)]
pub(in crate::sparql_rl) struct Part {
    pub position: Position,
    pub kind: PartKind,
}
#[derive(Clone, Debug, PartialEq)]
pub(in crate::sparql_rl) enum PartKind {
    Triple(TriplePattern),
    /// A path with `*`, `+` or `?` around it, or one with `!` where solutions are counted.
    Path(RepeatedPath),
    Filter(Expression),
    /// `FILTER NOT EXISTS { ... }`
    Absent(Pattern),
    Bind(Assignment),
    /// A `BIND` whose expression has no value, for the solutions of which that is true.
    Missing(Assignment),
    /// `GRAPH <urn:graph:base> { ... }`
    Base(Pattern),
    /// A group in the group.
    Nested(Pattern),
    Select(SubSelect),
}

/// `{ SELECT ... }`
#[derive(Clone, Debug, PartialEq)]
pub(in crate::sparql_rl) struct SubSelect {
    pub distinct: bool,
    pub projection: Projection,
    pub pattern: Pattern,
    /// The variables after `GROUP BY`, if it has that.
    pub keys: Option<Vec<Variable>>,
}
/// What a `SELECT` gives.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Projection {
    pub(in crate::sparql_rl) variables: Vec<Variable>,
    pub(in crate::sparql_rl) aggregates: Vec<AggregateAssignment>,
}
