//! The public side of the engine: a run from statements to facts and findings.
mod builder;
mod delivered;
mod drive;
mod error;
mod finding;
mod job;
mod nodes;
mod overturned;
mod received;
mod report;
mod shapes;
mod traits;
pub use builder::Engine;
pub use error::{EngineError, OverturnedRule, RefusedRule, RefusedStatement, RunCounts, RunEnd};
pub use finding::{
    Finding, FindingDetails, FindingKind, FoundStatement, Severity, ShapeDetails,
    ViolatedConstraint,
};
pub use traits::{Collected, ResultSink, StatementSource, Statements};

#[cfg(test)]
mod tests;
