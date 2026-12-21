//! Complete RDF 1.2 entailment for triple-term-free graphs under the mandatory
//! map, optionally extended by selected datatypes.
mod admission;
mod engine;
mod error;
mod selected;
mod types;
pub use engine::Rdf12Entailment;
pub use error::Rdf12EntailmentError;
pub use selected::{LiteralDatatypes, Rdf12SelectedMap, Rdf12SelectedReport};
pub(in crate::entailment) use selected::{
    MembershipTyper, SelectedReads, SelectedViolation, Unvalued, ViolationSink,
};
pub use types::{
    Rdf12EntailmentConfig, Rdf12EntailmentOutcome, Rdf12EntailmentReport, Rdf12Refutation,
    Rdf12Restriction,
};
