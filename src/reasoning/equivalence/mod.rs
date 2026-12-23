//! Equality by representatives with a proof of each fact, for any store.
//!
//! [`links`] keeps, for each term that another one represents, the fact that the two
//! are equal. [`merging`] finds terms that facts make equal, and states each fact about
//! such a term about its representative as well. All of this is done with the rules of
//! the shared catalogue, so each fact has an ordinary proof.
mod error;
mod limits;
mod links;
mod members;
mod merging;
mod run;
mod store;
pub use error::RepresentativeError;
pub use store::RepresentativeStore;
