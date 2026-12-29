//! Named rule sets that the library executes.
use super::{RuleBlock, RuleSelection};
use rdf_reasoning::{Exclusion, Preset, RuleId};
use serde::{Deserialize, Serialize};
use std::{error::Error, fmt, str::FromStr};

/// Precisely supported executable profile; distinct from compile-only presets.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ExecutionProfile {
    /// Only subclass transitivity and inherited membership, no axioms or other rules.
    #[serde(rename = "rdfs-subclass")]
    RdfsSubclass,
    /// Fourteen shared RDF/RDFS rules, without axioms or datatype processing.
    #[serde(rename = "rdfs-core")]
    RdfsCore,
    /// OWL 2 RL, every rule of its tables 4 to 9, together with the finite RDFS closure.
    ///
    /// It has axioms and datatypes as well as rules, so it needs a closure:
    /// [`Rdfs12Closure::with_profile`]. A [`Reasoner`] has its rules only.
    ///
    /// [`Rdfs12Closure::with_profile`]: crate::entailment::Rdfs12Closure::with_profile
    /// [`Reasoner`]: super::Reasoner
    #[serde(rename = "owl2-rl")]
    Owl2Rl,
}

impl ExecutionProfile {
    /// Stable profile name.
    pub const fn name(self) -> &'static str {
        self.preset().name()
    }
    /// Profile definition revision, independent of package implementation version.
    pub const fn revision(self) -> u32 {
        1
    }
    /// Shared semantic selection, independent of this executor's implementation.
    pub const fn preset(self) -> Preset {
        match self {
            Self::RdfsSubclass => Preset::RdfsSubclass,
            Self::RdfsCore => Preset::RdfsCore,
            Self::Owl2Rl => Preset::Owl2Rl,
        }
    }
    /// The rule blocks of the profile.
    #[must_use]
    pub fn selection(self) -> RuleSelection {
        match self {
            Self::RdfsSubclass => RuleSelection::default().with(RuleBlock::RdfsSubclass),
            Self::RdfsCore => RuleSelection::default().with(RuleBlock::RdfsCore),
            Self::Owl2Rl => RuleSelection::owl2_rl(),
        }
    }
    /// Exact identities of the flat rules that derive facts, from the shared catalogue, in
    /// execution order. [`Self::selection`] has the other rules of [`Self::Owl2Rl`] too.
    pub const fn rules(self) -> &'static [RuleId] {
        self.preset().rules()
    }
    /// Obligations that an execution of the profile leaves out.
    pub const fn exclusions(self) -> &'static [Exclusion] {
        match self {
            Self::RdfsSubclass | Self::RdfsCore => self.preset().exclusions(),
            // The closure adds what a finite program cannot state, but for these two, which
            // are about RDF and RDFS.
            Self::Owl2Rl => &[
                Exclusion::SimpleEntailmentChecking,
                Exclusion::TripleTermTyping,
            ],
        }
    }
}

impl FromStr for ExecutionProfile {
    type Err = ProfileError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        [Self::RdfsSubclass, Self::RdfsCore, Self::Owl2Rl]
            .into_iter()
            .find(|profile| profile.name() == value)
            .ok_or_else(|| ProfileError::new(value))
    }
}

/// Requested profile is not executable; no weaker profile was substituted.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProfileError(String);
impl ProfileError {
    pub(super) fn new(name: &str) -> Self {
        Self(name.to_owned())
    }
}
impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unsupported executable profile: {}", self.0)
    }
}
impl Error for ProfileError {}
