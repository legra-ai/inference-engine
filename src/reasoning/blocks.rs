//! Rule blocks: named sets of shared clauses that combine by union.
use super::{OwlPairRule, ProfileError};
use rdf_reasoning::{
    OwlCardinalityRuleId, OwlContradictionRuleId, OwlListRuleId, OwlRlAxiomId, Preset, RuleId,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fmt, str::FromStr};

/// A named block of rules from the shared catalogue. A block declares the blocks
/// it needs, and a selection of blocks always holds what they need: OWL 2 RL
/// repeats some RDFS rules (`cax-sco` is `rdfs9`, `prp-dom` is `rdfs2`), so
/// `owl-relational` needs `rdfs-owl-common`, which holds them once.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum RuleBlock {
    /// Subclass transitivity and inherited membership: `rdfs9`, `rdfs11`.
    #[serde(rename = "rdfs-subclass")]
    RdfsSubclass,
    /// The RDFS rules that OWL 2 RL repeats: domain, range, subproperty and
    /// subclass (`prp-dom`, `prp-rng`, `prp-spo1`, `scm-spo`, `cax-sco`, `scm-sco`).
    #[serde(rename = "rdfs-owl-common")]
    RdfsOwlCommon,
    /// The fourteen RDF/RDFS rules, without axioms or datatype processing.
    #[serde(rename = "rdfs-core")]
    RdfsCore,
    /// The thirty-six OWL 2 RL clauses without lists or `owl:sameAs`. A closure with axioms
    /// also has the facts that OWL 2 RL states: `prp-ap`, `cls-thing`, `cls-nothing1` and
    /// `dt-type1`.
    #[serde(rename = "owl-relational")]
    OwlRelational,
    /// The rules that make terms equal: `eq-ref`, `eq-sym`, `eq-trans`, `eq-rep-*`,
    /// `prp-fp`, `prp-ifp`, `prp-key`, `cls-maxc2`, `cls-maxqc3` and `cls-maxqc4`.
    #[serde(rename = "owl-equality")]
    OwlEquality,
    /// The OWL 2 RL rules that conclude `false`: `eq-diff1`, `eq-diff2`, `eq-diff3`,
    /// `prp-irp`, `prp-asyp`, `prp-pdw`, `prp-adp`, `prp-npa1`, `prp-npa2`,
    /// `cls-nothing2`, `cls-com`, `cls-maxc1`, `cls-maxqc1`, `cls-maxqc2`, `cax-dw` and
    /// `cax-adc`, all but the one about datatypes. They derive no fact. They find
    /// contradictions among the facts and what other blocks derive.
    #[serde(rename = "owl-consistency")]
    OwlConsistency,
    /// The seven OWL 2 RL rules that read a list and conclude a fact other than
    /// `owl:sameAs`: `prp-spo2`, `cls-int1`, `cls-int2`, `cls-uni`, `cls-oo`, `scm-int`
    /// and `scm-uni`.
    #[serde(rename = "owl-lists")]
    OwlLists,
}

impl RuleBlock {
    /// Every block, in the order of their names in help text.
    pub const ALL: [Self; 7] = [
        Self::RdfsSubclass,
        Self::RdfsOwlCommon,
        Self::RdfsCore,
        Self::OwlRelational,
        Self::OwlEquality,
        Self::OwlConsistency,
        Self::OwlLists,
    ];
    /// The name of the block on the command line and in metadata.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::RdfsSubclass => "rdfs-subclass",
            Self::RdfsOwlCommon => "rdfs-owl-common",
            Self::RdfsCore => "rdfs-core",
            Self::OwlRelational => "owl-relational",
            Self::OwlEquality => "owl-equality",
            Self::OwlConsistency => "owl-consistency",
            Self::OwlLists => "owl-lists",
        }
    }
    /// The blocks whose rules this block needs.
    #[must_use]
    pub const fn requires(self) -> &'static [Self] {
        match self {
            Self::RdfsSubclass | Self::OwlEquality | Self::OwlConsistency => &[],
            Self::RdfsOwlCommon => &[Self::RdfsSubclass],
            Self::RdfsCore | Self::OwlRelational | Self::OwlLists => &[Self::RdfsOwlCommon],
        }
    }
    /// The rules of this block itself that derive facts, without those of the blocks it
    /// needs.
    pub fn own_rules(self) -> impl Iterator<Item = RuleId> {
        let owned = move |rule: &RuleId| Self::of(*rule) == self;
        Preset::RdfsOwl2RlRelationalCore
            .rules()
            .iter()
            .copied()
            .filter(owned)
    }
    /// The one block that holds a rule of the flat catalogue.
    fn of(rule: RuleId) -> Self {
        use RuleId::{Rdf1, Rdfs2, Rdfs3, Rdfs4a, Rdfs4b, Rdfs5, Rdfs6, Rdfs7, Rdfs8, Rdfs9};
        use RuleId::{Rdfs10, Rdfs11, Rdfs12, Rdfs13};
        match rule {
            Rdfs9 | Rdfs11 => Self::RdfsSubclass,
            Rdfs2 | Rdfs3 | Rdfs5 | Rdfs7 => Self::RdfsOwlCommon,
            Rdf1 | Rdfs4a | Rdfs4b | Rdfs6 | Rdfs8 | Rdfs10 | Rdfs12 | Rdfs13 => Self::RdfsCore,
            _ if rule.has_owl_equality_semantics() => Self::OwlEquality,
            _ => Self::OwlRelational,
        }
    }
}
impl fmt::Display for RuleBlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
impl FromStr for RuleBlock {
    type Err = ProfileError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|block| block.name() == value)
            .ok_or_else(|| ProfileError::new(value))
    }
}

/// A union of rule blocks with everything they need. The order in which blocks
/// are added does not matter, adding a block twice or one already needed changes
/// nothing, and each rule is evaluated once.
#[derive(Clone, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct RuleSelection(
    // bounded: at most the seven blocks.
    BTreeSet<RuleBlock>,
);
impl RuleSelection {
    /// The rules of OWL 2 RL together with those of RDFS.
    ///
    /// Rules are not all of OWL 2 RL. It also has facts and datatypes, which a closure adds:
    /// [`Rdfs12Closure`](crate::entailment::Rdfs12Closure).
    #[must_use]
    pub fn owl2_rl() -> Self {
        [
            RuleBlock::RdfsCore,
            RuleBlock::OwlRelational,
            RuleBlock::OwlEquality,
            RuleBlock::OwlConsistency,
            RuleBlock::OwlLists,
        ]
        .into_iter()
        .collect()
    }
    /// Whether every block of the other selection is in this one.
    #[must_use]
    pub fn includes(&self, other: &Self) -> bool {
        self.0.is_superset(&other.0)
    }
    /// A block without those that it needs, to ask about its own rules. Not for a run.
    pub(super) fn only(block: RuleBlock) -> Self {
        Self(BTreeSet::from([block]))
    }
    /// Add a block and the blocks it needs.
    #[must_use]
    pub fn with(mut self, block: RuleBlock) -> Self {
        if self.0.insert(block) {
            self = block
                .requires()
                .iter()
                .fold(self, |selection, needed| selection.with(*needed));
        }
        self
    }
    /// The same rules but for those of `owl-equality`, if the selection has them.
    pub(crate) fn without_equality(&self) -> Option<Self> {
        let mut others = self.clone();
        others.0.remove(&RuleBlock::OwlEquality).then_some(others)
    }
    /// The rules that are left if a union-find makes terms equal, if the selection has
    /// equality. A term still equals itself by a rule.
    pub(crate) fn linking(&self) -> Option<impl Iterator<Item = RuleId> + '_> {
        let reflexive = |rule| {
            matches!(
                rule,
                RuleId::EqRefSubject | RuleId::EqRefPredicate | RuleId::EqRefObject
            )
        };
        let rules = self.rules();
        let left = rules.filter(move |r| !r.has_owl_equality_semantics() || reflexive(*r));
        self.contains(RuleBlock::OwlEquality).then_some(left)
    }
    /// The blocks, those needed by others included, in a fixed order.
    pub fn blocks(&self) -> impl Iterator<Item = RuleBlock> + '_ {
        self.0.iter().copied()
    }
    /// Whether the selection holds a block.
    #[must_use]
    pub fn contains(&self, block: RuleBlock) -> bool {
        self.0.contains(&block)
    }
    /// Whether no block is selected.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Each rule of the selection that derives facts, once, in the order of the shared
    /// catalogue.
    pub fn rules(&self) -> impl Iterator<Item = RuleId> + '_ {
        let all = Preset::RdfsOwl2RlRelationalCore.rules().iter().copied();
        all.filter(|rule| self.0.contains(&RuleBlock::of(*rule)))
    }
    /// The facts that OWL 2 RL states, which a closure with these rules has as axioms.
    pub fn axioms(&self) -> impl Iterator<Item = OwlRlAxiomId> + '_ {
        let all = OwlRlAxiomId::ALL.iter().copied();
        all.filter(|_| self.contains(RuleBlock::OwlRelational))
    }
    /// Each rule of the selection that finds contradictions and needs no list, once.
    pub fn checks(&self) -> impl Iterator<Item = OwlContradictionRuleId> + '_ {
        let all = OwlContradictionRuleId::ALL.iter().copied();
        all.filter(|_| self.contains(RuleBlock::OwlConsistency))
    }
    /// Each rule of the selection that finds contradictions between members of a list, once.
    pub fn pair_checks(&self) -> impl Iterator<Item = OwlPairRule> + '_ {
        let all = OwlPairRule::ALL.into_iter();
        all.filter(|_| self.contains(RuleBlock::OwlConsistency))
    }
    /// Each rule of the selection that makes two values equal as a restriction allows at
    /// most one, once.
    pub fn cardinality_rules(&self) -> impl Iterator<Item = OwlCardinalityRuleId> + '_ {
        let all = OwlCardinalityRuleId::ALL.iter().copied();
        all.filter(|_| self.contains(RuleBlock::OwlEquality))
    }
    /// Each rule of the selection that reads a list and concludes facts, once.
    pub fn list_rules(&self) -> impl Iterator<Item = OwlListRuleId> + '_ {
        use OwlListRuleId::{ClsInt1, ClsInt2, ClsOo, ClsUni, PrpSpo2, ScmInt, ScmUni};
        let all = [PrpSpo2, ClsInt1, ClsInt2, ClsUni, ClsOo, ScmInt, ScmUni];
        let selected = self.contains(RuleBlock::OwlLists);
        let lists = all.into_iter().filter(move |_| selected);
        let keys = self.contains(RuleBlock::OwlEquality);
        lists.chain(keys.then_some(OwlListRuleId::PrpKey))
    }
    /// What a run of these rules alone is, and what it is not, in one sentence.
    #[must_use]
    pub fn summary(&self) -> &'static str {
        let owl = [
            RuleBlock::OwlRelational,
            RuleBlock::OwlEquality,
            RuleBlock::OwlLists,
            RuleBlock::OwlConsistency,
        ];
        if owl.into_iter().any(|block| self.contains(block)) {
            if self.includes(&Self::owl2_rl()) {
                return "all OWL 2 RL clauses but those about datatypes, not OWL 2 RL";
            }
            "selected OWL 2 RL clauses, not OWL 2 RL"
        } else {
            "restricted profile, not full RDFS"
        }
    }
}
impl FromIterator<RuleBlock> for RuleSelection {
    fn from_iter<I: IntoIterator<Item = RuleBlock>>(blocks: I) -> Self {
        blocks.into_iter().fold(Self::default(), Self::with)
    }
}
impl fmt::Display for RuleSelection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for block in self.blocks() {
            if !first {
                f.write_str(",")?;
            }
            first = false;
            f.write_str(block.name())?;
        }
        Ok(())
    }
}
