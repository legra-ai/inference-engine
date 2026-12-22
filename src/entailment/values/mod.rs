//! Countermodels in which resources denote literal values of a datatype map.
mod assignment;
mod catalogue;
mod classify;
mod error;
mod model;
mod quotient;
mod scan;
pub(in crate::entailment) use assignment::{Assignments, Denotation};
pub(in crate::entailment) use catalogue::{RDF_TYPE, ValueCatalogue};
pub(in crate::entailment) use classify::{
    FixedValue, Isolation, RegionUse, ValueClassifier, ValueConflict, ValueResources,
};
pub use error::{ValueModelError, ValueModelLimits};
pub(in crate::entailment) use model::{ModelEquality, ModelGraph};
pub(in crate::entailment) use quotient::{
    Quotient, QuotientEquality, QuotientSource, QuotientTerms,
};
pub(in crate::entailment) use scan::{LiteralFree, TypedResources, ValueTerms};
