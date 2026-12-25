//! The public side of the engine: a run from statements to facts and findings.
mod builder;
mod delivered;
mod drive;
mod error;
mod finding;
mod job;
mod nodes;
mod received;
mod traits;
pub use builder::Engine;
pub use error::{EngineError, OverturnedRule, RefusedRule, RefusedStatement, RunCounts, RunEnd};
pub use finding::{Finding, FindingDetails, FindingKind, FoundStatement, Severity};
pub use traits::{Collected, ResultSink, StatementSource, Statements};

#[cfg(test)]
mod tests;
