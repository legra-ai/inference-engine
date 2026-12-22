//! What the checks of datatypes, of equality and of consistency found, in terms of
//! scratch storage.
use super::id::{GraphId, Id};
use crate::reasoning::OwlViolation;
use rdf_reasoning::{OwlContradictionRuleId, RdfMappedDatatypeSet};

/// The kinds of finding, in the order in which they are listed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FindingKind {
    IllTypedLiteral,
    LiteralOutsideDatatype,
    DatatypeAsValue,
    FalseDatatypeInclusion,
    EmptyValueIntersection,
    /// Two terms are equal, and stated to be different.
    EqualButStatedDifferent,
    EqualLiteralsWithDifferentValues,
    /// Two terms are equal, and RDF gives each a meaning of its own.
    EqualTermsWithFixedMeanings,
    /// Terms contradict each other, and are too many to find out which.
    TooManyContradictingTerms,
    /// An irreflexive property relates a term to itself.
    IrreflexiveProperty,
    /// A statement with an asymmetric property holds in both directions.
    AsymmetricProperty,
    /// A statement holds with two disjoint properties.
    DisjointProperties,
    /// A term is in two disjoint classes.
    DisjointClasses,
    /// A term is in a class and in its complement.
    ComplementClasses,
    /// A term is in the class without members.
    MemberOfNothing,
    /// A statement is denied by a negative property assertion.
    NegativeAssertion,
    /// A term has a value where a restriction allows at most 0.
    MaximumCardinality,
    UncheckedLiteral,
}
impl FindingKind {
    pub const ALL: [Self; 18] = [
        Self::IllTypedLiteral,
        Self::LiteralOutsideDatatype,
        Self::DatatypeAsValue,
        Self::FalseDatatypeInclusion,
        Self::EmptyValueIntersection,
        Self::EqualButStatedDifferent,
        Self::EqualLiteralsWithDifferentValues,
        Self::EqualTermsWithFixedMeanings,
        Self::TooManyContradictingTerms,
        Self::IrreflexiveProperty,
        Self::AsymmetricProperty,
        Self::DisjointProperties,
        Self::DisjointClasses,
        Self::ComplementClasses,
        Self::MemberOfNothing,
        Self::NegativeAssertion,
        Self::MaximumCardinality,
        Self::UncheckedLiteral,
    ];
    /// What the summary counts.
    pub const fn counted(self) -> &'static str {
        match self {
            Self::IllTypedLiteral => "literals without a valid lexical form",
            Self::LiteralOutsideDatatype => "literals outside a datatype required of them",
            Self::DatatypeAsValue => "datatypes used as a literal value",
            Self::FalseDatatypeInclusion => "false subclass statements between datatypes",
            Self::EmptyValueIntersection => "resources in datatypes without a common value",
            Self::EqualButStatedDifferent => "equalities of terms stated to be different",
            Self::EqualLiteralsWithDifferentValues => {
                "equalities of literals with different values"
            }
            Self::EqualTermsWithFixedMeanings => {
                "equalities of terms with a fixed meaning of their own"
            }
            Self::TooManyContradictingTerms => {
                "sets of equal terms with a contradiction and too many terms to resolve it"
            }
            Self::IrreflexiveProperty => "terms that an irreflexive property relates to themselves",
            Self::AsymmetricProperty => {
                "statements that hold in both directions with an asymmetric property"
            }
            Self::DisjointProperties => "statements that hold with two disjoint properties",
            Self::DisjointClasses => "members of two disjoint classes",
            Self::ComplementClasses => "members of a class and of its complement",
            Self::MemberOfNothing => "members of owl:Nothing",
            Self::NegativeAssertion => "statements that a negative property assertion denies",
            Self::MaximumCardinality => "values where a restriction allows none",
            Self::UncheckedLiteral => "literals too large to check",
        }
    }
    /// Whether the facts of the finding contradict each other by an inconsistency rule.
    /// All of them stay, and nothing that follows from them is left out.
    pub const fn is_kept(self) -> bool {
        matches!(
            self,
            Self::IrreflexiveProperty
                | Self::AsymmetricProperty
                | Self::DisjointProperties
                | Self::DisjointClasses
                | Self::ComplementClasses
                | Self::MemberOfNothing
                | Self::NegativeAssertion
                | Self::MaximumCardinality
        )
    }
}

/// One distinct finding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Finding {
    pub graph: GraphId,
    pub kind: FindingKind,
    /// The triple that shows the problem, if one does.
    pub statement: Option<[Id; 3]>,
    /// The literal or resource with the problem. For facts that contradict each other,
    /// what the statement contradicts: a class, a property, a restriction or a negative
    /// assertion, or else the object of the statement.
    pub member: Id,
    /// The datatypes that conflict with it.
    pub datatypes: RdfMappedDatatypeSet,
}

impl Finding {
    /// Facts that match an inconsistency rule. Where a rule is symmetric, both of its
    /// matches are the same finding.
    pub fn of_violation(graph: GraphId, violation: &OwlViolation<Id>) -> Self {
        use OwlContradictionRuleId as R;
        let statement = *violation.statement();
        let [s, p, o] = statement;
        let member = violation.contradicted().copied().unwrap_or(o);
        let (kind, statement, member) = match violation.rule {
            // Without representatives this is an ordinary rule.
            R::EqDiff1 => (FindingKind::EqualButStatedDifferent, statement, member),
            R::PrpIrp => (FindingKind::IrreflexiveProperty, statement, member),
            R::PrpAsyp => {
                let statement = statement.min([o, p, s]);
                (FindingKind::AsymmetricProperty, statement, statement[2])
            }
            R::PrpPdw => {
                let [p, member] = [p.min(member), p.max(member)];
                (FindingKind::DisjointProperties, [s, p, o], member)
            }
            R::CaxDw | R::ClsCom => {
                let [o, member] = [o.min(member), o.max(member)];
                let kind = if violation.rule == R::CaxDw {
                    FindingKind::DisjointClasses
                } else {
                    FindingKind::ComplementClasses
                };
                (kind, [s, p, o], member)
            }
            R::ClsNothing2 => (FindingKind::MemberOfNothing, statement, member),
            R::PrpNpa1 | R::PrpNpa2 => (FindingKind::NegativeAssertion, statement, member),
            R::ClsMaxc1 | R::ClsMaxqc1 | R::ClsMaxqc2 => {
                (FindingKind::MaximumCardinality, statement, member)
            }
        };
        Self {
            graph,
            kind,
            statement: Some(statement),
            member,
            datatypes: RdfMappedDatatypeSet::EMPTY,
        }
    }
    /// What the statement contradicts, if it is not a part of the statement.
    pub fn contradicted(&self) -> Option<Id> {
        use FindingKind as K;
        let named = matches!(
            self.kind,
            K::DisjointProperties
                | K::DisjointClasses
                | K::ComplementClasses
                | K::NegativeAssertion
                | K::MaximumCardinality
        );
        named.then_some(self.member)
    }
    /// The place of the finding among those of one graph and without datatypes.
    pub fn place(&self) -> (usize, Option<[Id; 3]>, Id) {
        (self.kind as usize, self.statement, self.member)
    }
}

/// Distinct findings per kind.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct FindingCounts([u64; FindingKind::ALL.len()]);
impl FindingCounts {
    pub fn add(&mut self, kind: FindingKind) {
        self.0[kind as usize] += 1;
    }
    /// What the conflicts did to the result. `merged` is whether equal terms have
    /// representatives; otherwise a stated difference is no reason to leave a fact out.
    pub fn effect(&self, merged: bool) -> &'static str {
        let is_kept = |kind: FindingKind| {
            kind.is_kept() || !merged && kind == FindingKind::EqualButStatedDifferent
        };
        let kept = self.iter().filter(|(kind, _)| is_kept(*kind)).count();
        match (kept, self.iter().count() - kept) {
            (_, 0) => "",
            (0, _) => "; conflicting facts were not derived",
            _ => "; some of the conflicting facts were not derived",
        }
    }
    pub fn total(&self) -> u64 {
        self.0.iter().sum()
    }
    /// Kinds that occur, with their counts.
    pub fn iter(&self) -> impl Iterator<Item = (FindingKind, u64)> {
        FindingKind::ALL
            .into_iter()
            .zip(self.0)
            .filter(|(_, count)| *count > 0)
    }
}
