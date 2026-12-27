//! From the text of a query to its `Plan`.
//!
//! What cannot be evaluated is refused here, so a run never finds that out later.
mod aggregates;
mod construct;
mod group;
mod links;
mod names;
mod query;
mod value;
