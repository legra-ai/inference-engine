#![doc = include_str!("../README.md")]

use datalog_structural_model::Program;
use rdf_reasoning::{Exclusion, Preset, PresetParseError};
use serde::Serialize;

// Some tests share their cases with those in `tests`.
#[cfg(all(test, feature = "engine"))]
extern crate self as inference_engine;

#[cfg(feature = "cli")]
pub mod cli;
mod cooperative;
#[cfg(feature = "engine")]
pub mod engine;
pub mod entailment;
#[cfg_attr(
    not(feature = "engine"),
    allow(
        dead_code,
        unused_imports,
        reason = "only the engine calculates values"
    )
)]
mod expressions;
mod lookahead;
pub mod reasoning;
pub mod shacl;
pub mod shacl12;
pub mod sparql_rl;
mod sparql_syntax;
pub mod xpath_pattern;

/// An exact shared RDF profile, compiled into portable checked Datalog rules.
///
/// This is a program description, not an evaluated closure or engine capability claim.
#[derive(Debug, Serialize)]
pub struct CompiledProfile {
    /// The selected semantic contract.
    pub preset: Preset,
    /// The shared rule catalogue's checked program.
    pub program: Program,
    /// Obligations deliberately excluded by this profile.
    pub exclusions: &'static [Exclusion],
}

impl CompiledProfile {
    /// Compile the finite rule catalogue for this preset without loading graph data.
    #[must_use]
    pub fn new(preset: Preset) -> Self {
        Self {
            preset,
            program: preset.program(),
            exclusions: preset.exclusions(),
        }
    }
}

/// Compile a named shared RDF profile, rejecting unknown or unsupported selectors.
///
/// # Errors
/// Returns the shared catalogue's typed parse error for an unsupported selector.
pub fn compile_profile(selector: &str) -> Result<CompiledProfile, PresetParseError> {
    selector.parse().map(CompiledProfile::new)
}

/// Enumerate exactly the finite set of available rule-profile selectors.
pub fn profiles() -> impl ExactSizeIterator<Item = &'static str> {
    Preset::ALL.iter().map(|preset| preset.name())
}

/// The rule sets that the command runs without `--rules`: every one that OWL 2 RL has.
/// `owl2-rl` is a name for them all.
pub const DEFAULT_RULE_SETS: [&str; 5] = [
    "rdfs",
    "owl-relational",
    "owl-equality",
    "owl-consistency",
    "owl-lists",
];

/// Every value that `--rules` accepts: `rdfs`, the RDFS closure, `owl2-rl`, and each
/// rule block of [`reasoning::RuleBlock`].
pub fn rule_sets() -> impl ExactSizeIterator<Item = &'static str> {
    const BLOCKS: usize = reasoning::RuleBlock::ALL.len();
    let mut all = [Preset::Rdfs.name(); BLOCKS + 2];
    all[1] = Preset::Owl2Rl.name();
    all[2..].copy_from_slice(&reasoning::RuleBlock::ALL.map(reasoning::RuleBlock::name));
    all.into_iter()
}

pub mod graph_analysis;
