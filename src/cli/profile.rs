//! What the command executes: a rule selection or the complete RDFS closure.
use super::datatypes::Mentions;
use crate::reasoning::{ExecutionProfile, LiteralRuleSelection, ProfileError};
use rdf_reasoning::{Preset, RdfMappedDatatype, RdfSelectedDatatype};
use std::{fmt, str::FromStr};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Profile {
    /// Only the rules of one shared selection.
    Rules(ExecutionProfile),
    /// The finite RDFS closure under a datatype map.
    Rdfs,
}
impl Profile {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rules(profile) => profile.name(),
            Self::Rdfs => Preset::Rdfs.name(),
        }
    }
}
impl FromStr for Profile {
    type Err = ProfileError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value == Preset::Rdfs.name() {
            Ok(Self::Rdfs)
        } else {
            value.parse().map(Self::Rules)
        }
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
