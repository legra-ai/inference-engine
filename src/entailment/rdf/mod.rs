//! Complete RDF 1.2 entailment for triple-term-free graphs under the default map.
mod admission;
mod engine;
mod error;
mod types;
pub use engine::Rdf12Entailment;
pub use error::Rdf12EntailmentError;
pub use types::{
    Rdf12EntailmentConfig, Rdf12EntailmentOutcome, Rdf12EntailmentReport, Rdf12Refutation,
    Rdf12Restriction,
};
