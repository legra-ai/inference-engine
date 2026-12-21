//! Disk-backed scratch storage on a thread of its own.
//!
//! `redb` blocks its caller, so one dedicated thread owns the database and the
//! output. Everything else talks to it through bounded channels: a full channel
//! suspends the sender, and rows are read only on the reader's demand.
mod axioms;
mod dictionary;
mod handle;
mod index;
mod log;
mod quota;
mod request;
mod row;
mod service;
mod tables;
mod volume;
pub(super) use handle::{Handle, RowStream};
pub(super) use request::{Assertion, EncodedTerm, Statistics};
pub(super) use row::{Position, Selection};
pub(super) use service::Service;
