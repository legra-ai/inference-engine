use super::Group;
use crate::sparql_syntax::{Expression, Position, Variable};

/// An expression with what has to be calculated before it.
///
/// `EXISTS` and aggregates stand in the expression as variables that no text can name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Value {
    pub expression: Expression,
    /// From left to right.
    pub computed: Vec<Computed>,
}

/// A part of an expression that is no function of values.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Computed {
    pub position: Position,
    /// What stands for it in the expression.
    pub variable: Variable,
    pub kind: ComputedKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ComputedKind {
    /// `EXISTS { }`. `NOT EXISTS` is the operator `!` with this.
    Exists(Group),
    Aggregate(Aggregate),
}

/// The use of an aggregate function.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Aggregate {
    pub kind: AggregateKind,
    pub distinct: bool,
    /// `None` for `COUNT(*)`.
    pub argument: Option<Box<Value>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum AggregateKind {
    Count,
    Sum,
    Min,
    Max,
    Avg,
    Sample,
    GroupConcat { separator: String },
}
