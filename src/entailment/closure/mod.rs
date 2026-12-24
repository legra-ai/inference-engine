//! The finite RDFS closure of one RDF 1.2 graph under a datatype map.
mod axioms;
mod constants;
mod engine;
mod error;
mod proposition;
mod resources;
mod terms;
mod tolerant;
mod types;
pub use engine::Rdfs12Closure;
pub use error::Rdfs12ClosureError;
pub use proposition::{Rdfs12PropositionCursor, Rdfs12PropositionView};
pub use tolerant::{Rdfs12Finding, Rdfs12FindingSink, Rdfs12TolerantReport};
pub use types::{
    PropositionTypings, Rdfs12ClosureConfig, Rdfs12ClosureOutcome, Rdfs12ClosureReport,
};
