//! What a run executes: rule blocks, with or without the complete RDFS closure.
use super::datatypes::Mentions;
use crate::{
    reasoning::{LiteralRuleSelection, ProfileError, RuleBlock, RuleSelection},
    shacl::Entailment,
};
use rdf_reasoning::{
    NumericIdentityPolicy, Preset, RdfMappedDatatype, RdfMappedDatatypeSet, RdfSelectedDatatype,
};
use std::{collections::BTreeSet, fmt, str::FromStr};

/// Rules with a name: the RDFS closure, OWL 2 RL, or a block of rules.
///
/// The names are those of `--rules`. See [`rule_sets`](crate::rule_sets).
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum RuleSet {
    /// The finite RDFS closure under a datatype map, with the rules of `rdfs-core`.
    Rdfs,
    /// The closure with every block of OWL 2 RL.
    Owl2Rl,
    /// The rules of one block and of the blocks it needs.
    Block(RuleBlock),
}
impl RuleSet {
    /// The name in `--rules`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rdfs => Preset::Rdfs.name(),
            Self::Owl2Rl => Preset::Owl2Rl.name(),
            Self::Block(block) => block.name(),
        }
    }
    /// The rule blocks that this set runs.
    fn selection(self) -> RuleSelection {
        match self {
            Self::Rdfs => RuleSelection::default().with(RuleBlock::RdfsCore),
            Self::Owl2Rl => RuleSelection::owl2_rl(),
            Self::Block(block) => RuleSelection::default().with(block),
        }
    }
    /// Whether this set computes the RDFS closure.
    fn closure(self) -> bool {
        matches!(self, Self::Rdfs | Self::Owl2Rl)
    }
    /// Whether this set has everything that the other has.
    fn covers(self, other: Self) -> bool {
        (self.closure() || !other.closure()) && self.selection().includes(&other.selection())
    }
    /// The rule sets that are OWL 2 RL together.
    fn parts() -> impl Iterator<Item = Self> {
        crate::DEFAULT_RULE_SETS
            .into_iter()
            .map(|name| name.parse().expect("every default rule set has a name"))
    }
}
impl FromStr for RuleSet {
    type Err = ProfileError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value == Preset::Rdfs.name() {
            return Ok(Self::Rdfs);
        }
        if value == Preset::Owl2Rl.name() {
            return Ok(Self::Owl2Rl);
        }
        value.parse().map(Self::Block)
    }
}

/// Whether literals mean what OWL 2 RL says, as far as arguments decide it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LiteralMeaning {
    Standard,
    /// Other numbers than in the standard are the same.
    OtherNumbers,
    /// A datatype of the standard is not interpreted.
    FewerDatatypes,
}
impl LiteralMeaning {
    pub fn new(policy: NumericIdentityPolicy, ignored: &[IgnoredDatatype]) -> Self {
        let mut standard = LiteralRuleSelection::owl2_rl().rules();
        if policy != NumericIdentityPolicy::XsdValueSpaces {
            Self::OtherNumbers
        } else if standard.any(|datatype| ignored.iter().any(|i| i.covers(datatype))) {
            Self::FewerDatatypes
        } else {
            Self::Standard
        }
    }
}

/// The union of every named `--rules` value: each rule once, whatever the order, and a
/// set already covered by another changes nothing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Rules {
    closure: bool,
    selection: RuleSelection,
    meaning: LiteralMeaning,
    // bounded: one per rule set, of which there are few.
    requested: BTreeSet<RuleSet>,
}
impl Rules {
    /// `owl2-rl` is the name of a standard. A run that does not follow it, because other
    /// arguments change what literals mean, has the names of its parts.
    pub fn new(sets: &[RuleSet], meaning: LiteralMeaning) -> Self {
        // bounded: one per rule set, of which there are few.
        let sets: Vec<RuleSet> = sets
            .iter()
            .flat_map(|set| match set {
                RuleSet::Owl2Rl if meaning != LiteralMeaning::Standard => {
                    RuleSet::parts().collect()
                }
                set => vec![*set],
            })
            .collect();
        let selection = sets
            .iter()
            .map(|set| set.selection())
            .fold(RuleSelection::default(), |all, one| {
                one.blocks().fold(all, RuleSelection::with)
            });
        // A set is named only if no other one covers it.
        let covered = |set: &RuleSet| sets.iter().any(|other| other != set && other.covers(*set));
        let requested = sets.iter().copied().filter(|set| !covered(set)).collect();
        Self {
            closure: sets.iter().any(|set| set.closure()),
            selection,
            meaning,
            requested,
        }
    }
    /// Whether the run computes the RDFS closure.
    pub const fn closure(&self) -> bool {
        self.closure
    }
    /// Whether the run infers what a shapes graph can ask for.
    pub fn entails(&self, entailment: Entailment) -> bool {
        let is_owl = || self.selection.includes(&RuleSelection::owl2_rl());
        match entailment {
            Entailment::Rdfs => self.closure,
            Entailment::Owl2Rl => {
                self.closure && is_owl() && self.meaning == LiteralMeaning::Standard
            }
            Entailment::Rules => false,
        }
    }
    /// Whether terms that are equal get one representative.
    pub fn equality(&self) -> bool {
        self.selection.contains(RuleBlock::OwlEquality)
    }
    /// Whether the run can find problems in the data.
    pub fn checks(&self) -> bool {
        let checking = [
            RuleBlock::OwlEquality,
            RuleBlock::OwlConsistency,
            RuleBlock::OwlLists,
        ];
        self.closure
            || checking
                .into_iter()
                .any(|block| self.selection.contains(block))
    }
    /// Whether no rule set is named, so that all rules come from rule files.
    pub fn is_empty(&self) -> bool {
        self.requested.is_empty()
    }
    /// Every rule block that the run applies, those needed by others included.
    pub const fn selection(&self) -> &RuleSelection {
        &self.selection
    }
    /// The datatypes whose literals have a value. `rdf:PlainLiteral` is one only with the rules
    /// of OWL 2 RL that have it.
    pub fn datatypes(&self, ignored: &[IgnoredDatatype]) -> RdfMappedDatatypeSet {
        let plain = IgnoredDatatype::One(RdfSelectedDatatype::PlainLiteral);
        let is_known = self.selection.contains(RuleBlock::OwlRelational);
        // bounded: as many as the caller names, and one.
        let mut ignored = ignored.to_vec();
        ignored.extend((!is_known).then_some(plain));
        IgnoredDatatype::recognized(&ignored)
    }
    /// The rule sets as given, without those covered by others: `rdfs`, or
    /// `rdfs,owl-relational`.
    pub fn name(&self) -> String {
        let names: Vec<_> = self.requested.iter().map(|set| set.name()).collect();
        names.join(",")
    }
    /// What the run is of OWL 2 RL, in one sentence, if it has any of its blocks.
    pub fn standard(&self) -> Option<&'static str> {
        let owl = [
            RuleBlock::OwlRelational,
            RuleBlock::OwlEquality,
            RuleBlock::OwlConsistency,
            RuleBlock::OwlLists,
        ];
        if !owl.into_iter().any(|block| self.selection.contains(block)) {
            return None;
        }
        if !self.closure || !self.selection.includes(&RuleSelection::owl2_rl()) {
            return Some("selected OWL 2 RL clauses, not OWL 2 RL");
        }
        Some(match self.meaning {
            LiteralMeaning::Standard => "all rules of OWL 2 RL",
            LiteralMeaning::OtherNumbers => {
                "all rules of OWL 2 RL, but not OWL 2 RL: --numeric-identity compares numbers \
                 in another way"
            }
            LiteralMeaning::FewerDatatypes => {
                "all rules of OWL 2 RL, but not OWL 2 RL: --ignore-datatype leaves out some of \
                 its datatypes"
            }
        })
    }
    /// Every selected rule set: `owl2-rl` and `rdfs` if requested, then every block.
    pub fn every_name(&self) -> impl Iterator<Item = &'static str> + '_ {
        let owl = self.requested.contains(&RuleSet::Owl2Rl);
        let owl = owl.then_some(Preset::Owl2Rl.name());
        let rdfs = self.closure.then_some(Preset::Rdfs.name());
        owl.into_iter()
            .chain(rdfs)
            .chain(self.selection.blocks().map(RuleBlock::name))
    }
}

/// Which datatypes the map leaves out: one by IRI or `xsd:` or `rdf:` name, or all
/// that can be left out.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum IgnoredDatatype {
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
    fn recognized(ignored: &[Self]) -> RdfMappedDatatypeSet {
        let selected = RdfSelectedDatatype::ALL.into_iter();
        RdfMappedDatatypeSet::with_defaults(
            selected.filter(|datatype| !ignored.iter().any(|ignored| ignored.covers(*datatype))),
        )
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
pub(crate) enum DatatypeError {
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
