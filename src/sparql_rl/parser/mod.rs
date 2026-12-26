//! The grammar of rule sets, on top of the parser for SPARQL syntax.

mod body;
#[cfg(feature = "engine")]
mod construct;
mod document;
mod group;

pub(super) use document::RuleParser;
