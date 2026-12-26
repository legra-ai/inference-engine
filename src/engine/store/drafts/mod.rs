//! What the rules of a shapes graph conclude, if some facts are no result (ADR 0026).
//!
//! Expected and temporary facts take part in a run, and what the named rules conclude from them
//! must not stay either. Rows are never taken out of a graph. Such a program runs on drafts:
//! copies of the graph of which nothing is written or counted. A draft keeps apart what the
//! rules of the program conclude. From that, `TakingBack` removes
//! what is no result, and the graph itself then starts with the rest.

mod checks;
mod draft;
mod findings;
mod taken_back;

pub(crate) use checks::{Failed, KnownChecks};
pub(crate) use draft::Concluded;
pub(super) use draft::Draft;
