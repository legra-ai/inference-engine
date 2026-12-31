//! The complete engine: the store that spills to disk, the evaluation of the rules, and the
//! findings (ADR 0024).
//!
//! [`Engine::run`] reads statements from a [`StatementSource`] and gives what follows from them,
//! and what is wrong with them, to a [`ResultSink`]. The command `inference-engine` has the same
//! evaluation, so both find the same.
//!
//! It reads no files: statements come and go as the types of `rdf_structural_model`.
//!
//! **This interface is experimental.** It can change in any release.
#![cfg_attr(
    not(feature = "cli"),
    allow(dead_code, unused_imports, reason = "the command uses more of this")
)]
pub(crate) mod choice;
mod closure;
pub(crate) mod combined;
mod contradictions;
pub(crate) mod datatypes;
pub(crate) mod delivery;
mod evaluation;
mod failure;
pub(crate) mod finding;
pub(crate) mod findings;
pub(crate) mod id;
mod limit;
pub(crate) mod named_term;
mod prepared;
pub(crate) mod profile;
pub(crate) mod rdf;
mod repeats;
mod run;
mod settings;
mod shacl_rules;
mod shapes_on;
mod short;
pub(crate) mod source;
pub(crate) mod spelled;
pub(crate) mod store;
mod terms;
pub(crate) mod thread;
pub(crate) mod unused;
pub(crate) mod unvalued;
mod validation;
mod words;
pub(crate) mod work;
pub use crate::reasoning::OverturnedPart;
pub use choice::SameAs;
pub(crate) use choice::ShownTo;
pub(crate) use closure::ClosureNotes;
pub(crate) use contradictions::Announce;
pub(crate) use delivery::Delivery;
pub(crate) use evaluation::{Evaluation, Limits, Program, RuleNames, Rules};
pub use finding::{FindingKind as ProblemKind, HiddenTerms};
pub use limit::Limit;
pub(crate) use prepared::PreparedRules;
pub use profile::RuleSet;
pub(crate) use repeats::Repeats;
pub use run::{
    Collected, Engine, EngineError, Finding, FindingDetails, FindingKind, FoundStatement,
    OverturnedRule, RefusedRule, RefusedStatement, ResultSink, RunCounts, RunEnd, Severity,
    ShapeDetails, StatementSource, Statements, ViolatedConstraint,
};
pub use settings::ScratchFiles;
pub(crate) use settings::Settings;
pub(crate) use shacl_rules::{AppliedRules, RulesOutcome, RulesWanted, ShaclRules};
pub use shapes_on::ShapesOn;
pub(crate) use shapes_on::{Seen, View as ShapesView};
pub(crate) use short::Short;
pub(crate) use store::validation::{ShapeResult, Unfollowed};
pub(crate) use store::{PreparedQuery, UnsupportedQuery};
pub use unused::UnusedReason;
pub use validation::ShapesRefusal;
pub(crate) use validation::{
    ShaclOutcome, ShapesApart, ShapesFailure, ShapesOfInput, ShapesOutcome, Validation,
};
