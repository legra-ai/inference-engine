use super::{LiteralOccurrence, ProgramError, RuleReference, TermOccurrence};
use rdf_reasoning::{
    OwlDatatypeRuleId, OwlRlAxiomId, Rdf12AxiomId, Rdf12ExistentialAxiomId, Rdf12LiteralRuleId,
    Rdf12OccurrenceRuleId, Rdf12PropositionRuleId, RdfMappedDatatype, RdfSelectedDatatype,
};
use serde::{Deserialize, Serialize};
use std::{
    error::Error,
    fmt,
    num::{NonZeroU32, NonZeroU64},
};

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

/// The facts that a rule used, one for each of its premises and in their order. A rule
/// that states a fact has none.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Premises<T>(
    // bounded: the premises of one finite rule.
    Vec<[T; 3]>,
);
impl<T> Premises<T> {
    /// Facts in the order of the premises of the rule.
    #[must_use]
    pub const fn new(facts: Vec<[T; 3]>) -> Self {
        Self(facts)
    }
    /// Iterate over the facts, in the order of the premises of the rule.
    pub fn iter(&self) -> std::slice::Iter<'_, [T; 3]> {
        self.0.iter()
    }
    /// The facts, in the order of the premises of the rule.
    #[must_use]
    pub fn as_slice(&self) -> &[[T; 3]] {
        &self.0
    }
}
impl<'a, T> IntoIterator for &'a Premises<T> {
    type Item = &'a [T; 3];
    type IntoIter = std::slice::Iter<'a, [T; 3]>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Standard axiom authority; the inference tuple supplies the exact ground identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum AxiomFamily {
    /// A finite family from RDF 1.2 Semantics CRD 2026-09-24.
    Rdf12(Rdf12AxiomId),
    /// A checked canonical container IRI's RDF/RDFS vocabulary axioms.
    Rdf12Container,
    /// Nonempty-class requirement, realized by a fresh scoped blank witness.
    Rdf12Existential(Rdf12ExistentialAxiomId),
    /// Explicitly selected shared optional datatype class declarations.
    Selected(RdfSelectedDatatype),
    /// A finite family of facts that OWL 2 RL states.
    Owl2Rl(OwlRlAxiomId),
}

/// Exact derivation authority, distinguishing premises from ground axioms.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Evidence<T> {
    /// A rule fired on these exact body tuples.
    Rule {
        /// Which rule: one of the shared catalogue, or of the caller's program.
        rule: RuleReference,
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
    /// Two different literals have the same value, so they are equal.
    EqualValues {
        /// Exact shared clause identity, which is `dt-eq`.
        rule: OwlDatatypeRuleId,
        /// The literals as they are written, in the order of the fact.
        literals: [T; 2],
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
#[non_exhaustive]
pub enum Limit {
    /// Round count reached before proving a fixpoint.
    Rounds,
    /// Maximum number of novel inferred tuples.
    Inferred,
    /// Maximum examined cursor rows.
    Matches,
    /// Members of the lists that rules need in memory as a whole.
    ListMembers,
}

/// Failure of the entire attempt; any staged output must remain unpublished.
#[derive(Debug)]
#[non_exhaustive]
pub enum ReasoningError<E> {
    /// Fallible backend read, resolution or write failed.
    Storage(E),
    /// Backend returned a tuple outside an exact requested premise probe.
    InvalidProbe,
    /// Caller cancelled or superseded the attempt.
    Cancelled,
    /// Explicit budget prevented complete closure.
    LimitExceeded(Limit),
    /// The facts contradict each other: they make two terms equal that cannot be, or
    /// match an inconsistency rule.
    Inconsistent,
    /// The store does not say what number a maximum cardinality is, and a rule needs it.
    /// See [`super::ReasoningStore::cardinality`].
    UnknownCardinality,
    /// The store has no term for a constant of the program that is no IRI, and a rule
    /// needs it. See [`super::ReasoningStore::resolve_constant`].
    UnsupportedConstant,
    /// The store does not say what a triple term consists of, and a rule needs it. See
    /// [`super::TripleSource::triple_term`].
    UnknownTripleTerm,
    /// A rule used a negated premise or a group, and a fact that came later makes it wrong. This only
    /// happens if the program runs together with other rules, or if terms become equal. The
    /// store got the facts: see [`super::ReasoningStore::overturned`].
    NegationOverturned {
        /// The rule that used it.
        rule: RuleReference,
    },
    /// The store keeps representatives of equal terms, but does not say whether they make a
    /// negated premise wrong, and a rule has one.
    UnsupportedNegation,
    /// A rule calculates something, and the store leaves the rules to the executor, which
    /// does not know the texts of terms.
    UnsupportedCalculation,
    /// A rule asks for facts of the input alone, and the store leaves the rules to the
    /// executor, which does not know which facts those are.
    UnknownInput,
    /// A shared axiom is not an empty-body ground triple of IRI constants.
    UnsupportedAxiom,
    /// A shared definition of another phase uses something that this phase cannot do.
    UnsupportedProgram(ProgramError),
}
impl<E> From<ProgramError> for ReasoningError<E> {
    fn from(error: ProgramError) -> Self {
        Self::UnsupportedProgram(error)
    }
}
impl<E: fmt::Display> fmt::Display for ReasoningError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => write!(f, "reasoning storage failed: {error}"),
            Self::InvalidProbe => {
                f.write_str("reasoning snapshot returned a row outside an exact probe")
            }
            Self::Cancelled => f.write_str("reasoning cancelled"),
            Self::Inconsistent => f.write_str("the facts contradict each other"),
            Self::UnknownCardinality => {
                f.write_str("the store does not interpret the literal of a maximum cardinality")
            }
            Self::UnsupportedConstant => {
                f.write_str("the store has no term for a literal, blank node or triple term")
            }
            Self::UnknownTripleTerm => {
                f.write_str("the store does not say what a triple term consists of")
            }
            Self::NegationOverturned { .. } => f.write_str(
                "a rule used that something is absent or a group is complete, and a fact that came later contradicts that",
            ),
            Self::UnsupportedNegation => f.write_str(
                "the store cannot tell whether equal terms make a negated premise wrong",
            ),
            Self::UnsupportedCalculation => {
                f.write_str("the store cannot calculate the expressions of a FILTER, SET or GROUP")
            }
            Self::LimitExceeded(limit) => write!(
                f,
                "reasoning {} limit exceeded",
                match limit {
                    Limit::Rounds => "rounds",
                    Limit::Inferred => "inferred",
                    Limit::Matches => "matches",
                    Limit::ListMembers => "list members",
                }
            ),
            Self::UnknownInput => {
                f.write_str("the store does not say which facts are from the input, as GROUND asks")
            }
            Self::UnsupportedAxiom => f.write_str("unsupported shared ground axiom definition"),
            Self::UnsupportedProgram(error) => write!(f, "unsupported shared rule: {error}"),
        }
    }
}
impl<E: Error + 'static> Error for ReasoningError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Storage(error) => Some(error),
            Self::UnsupportedProgram(error) => Some(error),
            _ => None,
        }
    }
}
/// What becomes of what the rules of a step conclude, in a program for SHACL rules.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Conclusions {
    /// They are a result, also if the same facts are gone later as expected ones.
    Lasting,
    /// The rules of the layer expect them. They are gone after it, unless a rule concluded them, too.
    Expected,
}
