use super::{LiteralOccurrence, TermOccurrence};
use rdf_reasoning::{
    Exclusion, Preset, Rdf12AxiomId, Rdf12DatatypeConflictId, Rdf12ExistentialAxiomId,
    Rdf12LiteralRuleId, Rdf12OccurrenceRuleId, Rdf12PropositionRuleId, RdfMappedDatatype,
    RdfSelectedDatatype, RdfSelectedDatatypeConflictId, RuleId,
};
use serde::{Deserialize, Serialize};
use std::{
    error::Error,
    fmt,
    num::{NonZeroU32, NonZeroU64},
    str::FromStr,
};

/// Precisely supported executable profile; distinct from compile-only presets.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ExecutionProfile {
    /// Only subclass transitivity and inherited membership, no axioms or other rules.
    #[serde(rename = "rdfs-subclass")]
    RdfsSubclass,
    /// Fourteen shared RDF/RDFS rules, without axioms or datatype processing.
    #[serde(rename = "rdfs-core")]
    RdfsCore,
}

impl ExecutionProfile {
    /// Stable profile name; this is not full RDFS support.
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
        }
    }
    /// Exact rule identities from the shared catalogue, in execution order.
    pub const fn rules(self) -> &'static [RuleId] {
        self.preset().rules()
    }
    /// Obligations deliberately excluded by the shared semantic selection.
    pub const fn exclusions(self) -> &'static [Exclusion] {
        self.preset().exclusions()
    }
}

impl FromStr for ExecutionProfile {
    type Err = ProfileError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "rdfs-subclass" => Ok(Self::RdfsSubclass),
            "rdfs-core" => Ok(Self::RdfsCore),
            _ => Err(ProfileError(value.to_owned())),
        }
    }
}

/// Requested profile is not executable; no weaker profile was substituted.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProfileError(String);
impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unsupported executable profile: {}", self.0)
    }
}
impl Error for ProfileError {}

/// Explicit finite work/output limits; reaching a limit fails the attempt.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunLimits {
    pub(super) rounds: NonZeroU32,
    pub(super) inferred: NonZeroU64,
    pub(super) matches: NonZeroU64,
}
impl RunLimits {
    /// The novel-tuple cap.
    pub(crate) const fn inferred(self) -> NonZeroU64 {
        self.inferred
    }
    /// Set maximum rounds (including the final empty round), novel tuples and
    /// examined cursor rows. The caller separately budgets scratch disk/I/O.
    pub const fn new(rounds: NonZeroU32, inferred: NonZeroU64, matches: NonZeroU64) -> Self {
        Self {
            rounds,
            inferred,
            matches,
        }
    }
}

/// Exact bounded witness arity, without invented or repeated premise tuples.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Premises<T> {
    /// A unary rule used one matching body tuple.
    One([T; 3]),
    /// A join rule used two matching body tuples in shared definition order.
    Two([[T; 3]; 2]),
}
impl<T> Premises<T> {
    /// Iterate matching body tuples in rule order, preserving exact arity.
    pub fn iter(&self) -> std::slice::Iter<'_, [T; 3]> {
        match self {
            Self::One(tuple) => std::slice::from_ref(tuple).iter(),
            Self::Two(tuples) => tuples.iter(),
        }
    }
}
impl<T> From<[[T; 3]; 2]> for Premises<T> {
    fn from(tuples: [[T; 3]; 2]) -> Self {
        Self::Two(tuples)
    }
}

/// Standard axiom authority; the inference tuple supplies the exact ground identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum AxiomFamily {
    /// A finite family from RDF 1.2 Semantics CRD 2026-09-24.
    Rdf12(Rdf12AxiomId),
    /// A checked canonical container IRI's RDF/RDFS vocabulary axioms.
    Rdf12Container,
    /// Nonempty-class requirement, realized by a fresh scoped blank witness.
    Rdf12Existential(Rdf12ExistentialAxiomId),
    /// Explicitly selected shared optional datatype class declarations.
    Selected(RdfSelectedDatatype),
}

/// Exact derivation authority, distinguishing premises from ground axioms.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Evidence<T> {
    /// A shared rule fired on these exact body tuples.
    Rule {
        /// Catalogue rule identity.
        rule: RuleId,
        /// Body tuples in shared definition order.
        premises: Premises<T>,
    },
    /// A ground standard axiom has no rule premises.
    Axiom(AxiomFamily),
    /// A shared literal-typing clause consumed validated semantic metadata.
    Literal {
        /// Exact parameterized shared clause identity.
        rule: Rdf12LiteralRuleId,
        /// Original selected root and literal key, including source/target role.
        occurrence: LiteralOccurrence<T>,
        /// Exact validated lexical byte count; not a lexical value replacement.
        lexical_bytes: u64,
    },
    /// A shared rule consumed a trusted structural occurrence, not an RDF assertion.
    Occurrence {
        /// Exact shared occurrence clause identity.
        rule: Rdf12OccurrenceRuleId,
        /// Original root, actual parent, path and source/target role.
        occurrence: TermOccurrence<T>,
    },
    /// A finite shared proposition constructor used three exact RDF premises.
    Proposition {
        /// Exact shared constructor identity.
        rule: Rdf12PropositionRuleId,
        /// Property, subject-resource and object-resource evidence in definition order.
        premises: [[T; 3]; 3],
    },
    /// A selected shared optional-datatype GrdfD1 clause consumed validated metadata.
    SelectedLiteral {
        /// Exact explicitly selected shared datatype.
        rule: RdfSelectedDatatype,
        /// Original exact key, root, path and semantic phase.
        occurrence: LiteralOccurrence<T>,
        /// Complete validated lexical byte count.
        lexical_bytes: u64,
    },
    /// The datatype iff-condition: the literal's value is in this mandatory or
    /// selected datatype's value space.
    SelectedValue {
        /// Datatype whose value space contains the literal's value.
        datatype: RdfMappedDatatype,
        /// Original exact key, root, path and semantic phase.
        occurrence: LiteralOccurrence<T>,
        /// Complete validated lexical byte count.
        lexical_bytes: u64,
    },
    /// Every value a resource typed by `typing` may denote is in `datatype`'s
    /// value space, so the typing entails membership of `datatype`.
    ValueSpaceInclusion {
        /// Datatype containing every common value of `typing`.
        datatype: RdfMappedDatatype,
        /// The mapped datatypes typing the resource in the closure.
        typing: rdf_reasoning::RdfMappedDatatypeSet,
    },
    /// The assumption of one value case that the resource denotes a value of
    /// this datatype. It holds in that case only; it is not entailed.
    ValueAssignment {
        /// Datatype containing the value chosen in this case.
        datatype: RdfMappedDatatype,
    },
}

/// One novel tuple and its exact derivation authority.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inference<T> {
    /// Derived subject, predicate and object, preserving caller term identity.
    pub triple: [T; 3],
    /// Rule and premise witness, or explicit standard axiom family.
    pub evidence: Evidence<T>,
}

/// Completed work counters; returned only after successful fixpoint detection.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RunReport {
    /// Completed rounds, including the final round with no additions.
    pub rounds: u32,
    /// Examined cursor rows, including repeated probes across rounds.
    pub matches: u64,
    /// Novel inferred tuples, excluding asserted and inferred duplicates.
    pub inferred: u64,
}

/// Resource budget that prevented complete inference.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Limit {
    /// Round count reached before proving a fixpoint.
    Rounds,
    /// Maximum number of novel inferred tuples.
    Inferred,
    /// Maximum examined cursor rows.
    Matches,
}

/// Failure of the entire attempt; any staged output must remain unpublished.
#[derive(Debug)]
pub enum ReasoningError<E> {
    /// Fallible backend read, resolution or write failed.
    Storage(E),
    /// Backend returned a tuple outside an exact requested premise probe.
    InvalidProbe,
    /// Caller cancelled or superseded the attempt.
    Cancelled,
    /// Explicit budget prevented complete closure.
    LimitExceeded(Limit),
    /// Shared rule does not have a supported flat one- or two-body form.
    UnsupportedRule(RuleId),
    /// A shared axiom is not an empty-body ground triple of IRI constants.
    UnsupportedAxiom,
    /// A shared literal clause does not have the admitted metadata-premise shape.
    UnsupportedLiteralRule(Rdf12LiteralRuleId),
    /// Shared proposition constructor has an unsupported body or head shape.
    UnsupportedPropositionRule(Rdf12PropositionRuleId),
    /// Shared datatype conflict has an unsupported diagnostic or premise shape.
    UnsupportedDatatypeConflict(Rdf12DatatypeConflictId),
    /// Shared occurrence clause has an unsupported virtual-premise or head shape.
    UnsupportedOccurrenceRule(Rdf12OccurrenceRuleId),
    /// A selected optional metadata clause has an unsupported shape.
    UnsupportedSelectedLiteralRule(RdfSelectedDatatype),
    /// A selected-datatype diagnostic has an unsupported clause shape.
    UnsupportedSelectedDatatypeConflict(RdfSelectedDatatypeConflictId),
}
impl<E: fmt::Display> fmt::Display for ReasoningError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => write!(f, "reasoning storage failed: {error}"),
            Self::InvalidProbe => {
                f.write_str("reasoning snapshot returned a row outside an exact probe")
            }
            Self::Cancelled => f.write_str("reasoning cancelled"),
            Self::LimitExceeded(limit) => write!(
                f,
                "reasoning {} limit exceeded",
                match limit {
                    Limit::Rounds => "rounds",
                    Limit::Inferred => "inferred",
                    Limit::Matches => "matches",
                }
            ),
            Self::UnsupportedRule(rule) => {
                write!(f, "unsupported shared rule definition: {rule:?}")
            }
            Self::UnsupportedAxiom => f.write_str("unsupported shared ground axiom definition"),
            Self::UnsupportedSelectedDatatypeConflict(id) => {
                write!(f, "unsupported selected datatype diagnostic: {id:?}")
            }
            Self::UnsupportedSelectedLiteralRule(rule) => {
                write!(f, "unsupported selected literal clause: {rule:?}")
            }
            Self::UnsupportedLiteralRule(rule) => {
                write!(f, "unsupported shared literal rule definition: {rule:?}")
            }
            Self::UnsupportedOccurrenceRule(id) => {
                write!(f, "unsupported occurrence rule definition: {id:?}")
            }
            Self::UnsupportedDatatypeConflict(id) => {
                write!(f, "unsupported datatype conflict definition: {id:?}")
            }
            Self::UnsupportedPropositionRule(rule) => {
                write!(f, "unsupported proposition rule definition: {rule:?}")
            }
        }
    }
}
impl<E: Error + 'static> Error for ReasoningError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Storage(error) => Some(error),
            _ => None,
        }
    }
}
