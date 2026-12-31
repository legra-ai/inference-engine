//! Functions that a shapes graph makes of node expressions (SHACL 1.2 Node Expressions,
//! 16 November 2026, section 6).
mod call;
mod declared;
mod known;
mod notes;

pub(super) use call::{Open, Progress, Scope};
pub(super) use known::Known;
