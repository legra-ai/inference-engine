//! What the command executes: rule blocks, with or without the complete RDFS closure.
use super::datatypes::Mentions;
use crate::reasoning::{LiteralRuleSelection, ProfileError, RuleBlock, RuleSelection};
use rdf_reasoning::{Preset, RdfMappedDatatype, RdfMappedDatatypeSet, RdfSelectedDatatype};
use std::{collections::BTreeSet, fmt, str::FromStr};

/// One value of `--rules`: the RDFS closure, or a block of rules.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum RuleSet {
    /// The finite RDFS closure under a datatype map, with the rules of `rdfs-core`.
    Rdfs,
    /// The rules of one block and of the blocks it needs.
    Block(RuleBlock),
}
impl RuleSet {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rdfs => Preset::Rdfs.name(),
            Self::Block(block) => block.name(),
        }
    }
    /// The rule blocks that this set runs.
    fn selection(self) -> RuleSelection {
        match self {
            Self::Rdfs => RuleSelection::default().with(RuleBlock::RdfsCore),
            Self::Block(block) => RuleSelection::default().with(block),
        }
    }
}
impl FromStr for RuleSet {
    type Err = RuleSetError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value == Preset::Rdfs.name() {
            return Ok(Self::Rdfs);
        }
        if value.ends_with(".dl") || value.contains('/') {
            return Err(RuleSetError::File(value.to_owned()));
        }
        value
            .parse()
            .map(Self::Block)
            .map_err(RuleSetError::Unknown)
    }
}

/// A value of `--rules` that the command cannot run.
#[derive(Debug)]
pub(super) enum RuleSetError {
    Unknown(ProfileError),
    File(String),
}
impl fmt::Display for RuleSetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(error) => error.fmt(f),
            Self::File(path) => write!(f, "rule files are not supported yet: {path}"),
        }
    }
}
impl std::error::Error for RuleSetError {}

/// The union of every `--rules` value: each rule once, whatever the order, and a
/// set already covered by another changes nothing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Rules {
    closure: bool,
    selection: RuleSelection,
    // bounded: one per rule set, of which there are few.
    requested: BTreeSet<RuleSet>,
}
impl Rules {
    pub fn new(sets: &[RuleSet]) -> Self {
        let selection = sets
            .iter()
            .map(|set| set.selection())
            .fold(RuleSelection::default(), |all, one| {
                one.blocks().fold(all, RuleSelection::with)
            });
        // A set is named only if no other one covers it.
        let covered = |set: &RuleSet| {
            sets.iter().any(|other| {
                other != set && {
                    let other = other.selection();
                    set.selection().blocks().all(|block| other.contains(block))
                }
            })
        };
        let requested = sets.iter().copied().filter(|set| !covered(set)).collect();
        Self {
            closure: sets.contains(&RuleSet::Rdfs),
            selection,
            requested,
        }
    }
    /// Whether the run computes the RDFS closure.
    pub const fn closure(&self) -> bool {
        self.closure
    }
    /// Whether terms that are equal get one representative.
    pub fn equality(&self) -> bool {
        self.selection.contains(RuleBlock::OwlEquality)
    }
    /// Whether the run can find that a graph is inconsistent.
    pub fn checks(&self) -> bool {
        self.closure || self.equality() || self.selection.contains(RuleBlock::OwlConsistency)
    }
    /// Every rule block that the run applies, those needed by others included.
    pub const fn selection(&self) -> &RuleSelection {
        &self.selection
    }
    /// The rule sets as given, without those covered by others: `rdfs`, or
    /// `rdfs,owl-relational`.
    pub fn name(&self) -> String {
        let names: Vec<_> = self.requested.iter().map(|set| set.name()).collect();
        names.join(",")
    }
    /// Every selected rule set: `rdfs` if requested, then every block.
    pub fn every_name(&self) -> impl Iterator<Item = &'static str> + '_ {
        let rdfs = self.closure.then_some(Preset::Rdfs.name());
        rdfs.into_iter()
            .chain(self.selection.blocks().map(RuleBlock::name))
    }
}

/// Which datatypes the map leaves out: one by IRI or `xsd:` or `rdf:` name, or all
/// that can be left out.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum IgnoredDatatype {
    All,
    One(RdfSelectedDatatype),
}
impl IgnoredDatatype {
    fn covers(self, datatype: RdfSelectedDatatype) -> bool {
        match self {
            Self::All => true,
            Self::One(ignored) => ignored == datatype,
        }
    }
    /// Every datatype that is recognized.
    pub fn recognized(ignored: &[Self]) -> RdfMappedDatatypeSet {
        let selected = RdfSelectedDatatype::ALL.into_iter();
        RdfMappedDatatypeSet::with_defaults(
            selected.filter(|datatype| !ignored.iter().any(|ignored| ignored.covers(*datatype))),
        )
    }
    /// The datatypes among `mentioned` that are recognized. The mandatory ones are
    /// always recognized and are not part of a selection.
    pub fn selection(ignored: &[Self], mentioned: Mentions) -> LiteralRuleSelection {
        mentioned
            .0
            .iter()
            .filter_map(|datatype| match datatype {
                RdfMappedDatatype::Default(_) => None,
                RdfMappedDatatype::Selected(datatype) => Some(datatype),
            })
            .filter(|datatype| !ignored.iter().any(|ignored| ignored.covers(*datatype)))
            .fold(LiteralRuleSelection::default(), LiteralRuleSelection::with)
    }
}
impl FromStr for IgnoredDatatype {
    type Err = DatatypeError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value == "all" {
            return Ok(Self::All);
        }
        let iri = match value.split_once(':') {
            Some(("xsd", name)) => format!("http://www.w3.org/2001/XMLSchema#{name}"),
            Some(("rdf", name)) => format!("http://www.w3.org/1999/02/22-rdf-syntax-ns#{name}"),
            _ => value.to_owned(),
        };
        match Mentions::datatype(&iri) {
            Some(RdfMappedDatatype::Selected(datatype)) => Ok(Self::One(datatype)),
            Some(RdfMappedDatatype::Default(_)) => Err(DatatypeError::Mandatory(value.to_owned())),
            None => Err(DatatypeError::Unknown(value.to_owned())),
        }
    }
}

#[derive(Debug)]
pub(super) enum DatatypeError {
    Unknown(String),
    Mandatory(String),
}
impl fmt::Display for DatatypeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(name) => write!(f, "unsupported datatype: {name}"),
            Self::Mandatory(name) => write!(f, "RDF requires {name}, so it cannot be ignored"),
        }
    }
}
impl std::error::Error for DatatypeError {}
