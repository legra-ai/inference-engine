use super::{Group, Table, Value};
use crate::sparql_syntax::{Position, TriplePattern, Variable};

/// A whole query.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Query {
    pub form: QueryForm,
    /// Its pattern and modifiers. `ASK` and `CONSTRUCT` project nothing.
    pub select: Select,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum QueryForm {
    Ask,
    Select,
    /// With its template.
    Construct(Vec<TriplePattern>),
}

/// A `SELECT`, or what other queries have in common with one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Select {
    pub position: Position,
    pub duplicates: Duplicates,
    pub projection: Projection,
    pub pattern: Group,
    /// `GROUP BY`. Aggregates without it have one group with all solutions.
    pub keys: Option<Vec<GroupKey>>,
    pub having: Vec<Value>,
    pub order: Vec<SortKey>,
    pub offset: u64,
    pub limit: Option<u64>,
    /// `VALUES` after everything else.
    pub table: Option<Table>,
}

impl Select {
    /// One without modifiers.
    pub const fn new(
        position: Position,
        duplicates: Duplicates,
        projection: Projection,
        pattern: Group,
    ) -> Self {
        Self {
            position,
            duplicates,
            projection,
            pattern,
            keys: None,
            having: Vec::new(),
            order: Vec::new(),
            offset: 0,
            limit: None,
            table: None,
        }
    }
}

/// Whether equal solutions stay.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Duplicates {
    Keep,
    /// `DISTINCT`
    Remove,
    /// `REDUCED`: either way is right.
    MayRemove,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Projection {
    /// `*`
    All,
    /// In the order of the text.
    Some(Vec<Projected>),
}
impl Projection {
    pub const fn none() -> Self {
        Self::Some(Vec::new())
    }
}

/// `variable` or `(value AS variable)`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Projected {
    pub position: Position,
    pub variable: Variable,
    pub value: Option<Value>,
}

/// One part of `GROUP BY`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct GroupKey {
    pub position: Position,
    pub value: Value,
    /// The name it gets with `AS`, or its own if it is a variable.
    pub variable: Option<Variable>,
}

/// One part of `ORDER BY`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SortKey {
    pub value: Value,
    pub descending: bool,
}
