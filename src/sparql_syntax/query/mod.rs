//! SPARQL queries as their text has them: groups, sub-queries, aggregates and modifiers.

mod group;
mod prebound;
#[cfg(feature = "engine")]
mod properties;
mod scope;
mod select;
#[cfg(test)]
mod tests;
mod value;

pub(crate) use group::{Element, ElementKind, GraphName, Group, Table};
pub use prebound::QueryError;
pub(crate) use prebound::{PathVariable, Prebound};
pub(crate) use select::{
    Duplicates, GroupKey, Projected, Projection, Query, QueryForm, Select, SortKey,
};
pub(crate) use value::{Aggregate, AggregateKind, Computed, ComputedKind, Value};
