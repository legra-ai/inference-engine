//! Scratch storage: compressed sorted runs in memory, and on disk when memory is
//! short.
mod absent;
mod axioms;
mod batch;
mod budget;
mod closed_view;
mod compaction;
mod completion;
mod conditions;
mod derive;
mod dictionary;
mod disk;
mod drafts;
mod emit;
mod equality;
mod findings;
mod graph;
mod groups;
mod intersections;
mod key;
mod lexicon;
mod limits;
mod lists;
mod literals;
mod load;
mod named;
mod opening;
mod overturned;
mod owl_uses;
mod pairs;
mod paths;
mod pattern;
mod relation;
mod results;
mod rounds;
mod rule_queries;
mod run;
mod service;
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "SPARQL constraints and rules of SHACL are built on it"
    )
)]
mod solutions;
mod stated;
mod storage;
mod structures;
mod subclasses;
mod tasks;
mod term;
#[cfg(test)]
mod tests;
mod texts;
mod tiers;
mod tuples;
pub(crate) mod validation;
mod volume;
pub(crate) use batch::{Batch, BoxedError};
use budget::Budget;
pub(crate) use derive::Derivation;
pub(crate) use drafts::{Concluded, KnownChecks};
pub(crate) use equality::Equated;
pub(crate) use graph::{AsView, Base, Graph};
pub(crate) use intersections::Intersected;
pub(crate) use literals::Typing;
pub(crate) use load::LoadError;
pub(crate) use overturned::ReportedOverturned;
pub(crate) use pairs::Shared;
pub(crate) use pattern::PatternCursor;
pub(crate) use relation::View;
pub(crate) use results::{ReportedFinding, ReportedUse, Results, Statistics};
pub(crate) use rule_queries::KnownQueries;
pub(crate) use service::Handle;
pub(crate) use solutions::{PreparedQuery, UnsupportedQuery};
pub(crate) use stated::Stated;
use storage::Env;
pub(crate) use subclasses::KnownSubclasses;
pub(crate) use term::{EncodedTerm, LiteralTerm, TermLimits};
