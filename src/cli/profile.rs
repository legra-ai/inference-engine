//! What the command executes: a rule selection or the complete RDFS closure.
use crate::reasoning::{ExecutionProfile, LiteralRuleSelection, ProfileError};
use rdf_reasoning::{Preset, Rdf12Datatype, RdfSelectedDatatype};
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

/// One datatype of the map, by IRI or by its `xsd:` or `rdf:` name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DatatypeName {
    /// `xsd:string`, `rdf:langString` and `rdf:dirLangString` are always mapped.
    Mandatory,
    Selected(RdfSelectedDatatype),
}
impl DatatypeName {
    pub fn selection(names: &[Self]) -> LiteralRuleSelection {
        names
            .iter()
            .filter_map(|name| match name {
                Self::Mandatory => None,
                Self::Selected(datatype) => Some(*datatype),
            })
            .fold(LiteralRuleSelection::default(), LiteralRuleSelection::with)
    }
}
impl FromStr for DatatypeName {
    type Err = UnknownDatatype;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let iri = match value.split_once(':') {
            Some(("xsd", name)) => format!("http://www.w3.org/2001/XMLSchema#{name}"),
            Some(("rdf", name)) => format!("http://www.w3.org/1999/02/22-rdf-syntax-ns#{name}"),
            _ => value.to_owned(),
        };
        if Rdf12Datatype::recognize_iri(&iri).is_some() {
            return Ok(Self::Mandatory);
        }
        RdfSelectedDatatype::from_iri(&iri)
            .map(Self::Selected)
            .ok_or_else(|| UnknownDatatype(value.to_owned()))
    }
}

#[derive(Debug)]
pub(super) struct UnknownDatatype(String);
impl fmt::Display for UnknownDatatype {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unsupported datatype: {}", self.0)
    }
}
impl std::error::Error for UnknownDatatype {}
