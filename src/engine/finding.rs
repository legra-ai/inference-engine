//! What the checks of datatypes, of equality and of consistency found, in terms of
//! scratch storage.
use super::id::{GraphId, Id, TermClass};
use crate::reasoning::{MalformedList, OwlInconsistencyRule, OwlPairRule, OwlViolation};
use rdf_reasoning::{OwlContradictionRuleId, RdfMappedDatatypeSet};

/// The kinds of problem, in the order in which they are listed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FindingKind {
    /// A literal has no valid lexical form of its datatype.
    IllTypedLiteral,
    /// A literal has to be in a datatype, and is not.
    LiteralOutsideDatatype,
    /// A datatype is used as a value of one.
    DatatypeAsValue,
    /// A datatype is stated to be a subclass of one that lacks some of its values.
    FalseDatatypeInclusion,
    /// A term is in datatypes that have no value in common.
    EmptyValueIntersection,
    /// Two terms are equal, and stated to be different: directly, or in a list of terms
    /// that all are.
    EqualButStatedDifferent,
    /// Two literals are equal, and have different values.
    EqualLiteralsWithDifferentValues,
    /// Two terms are equal, and RDF gives each a meaning of its own.
    EqualTermsWithFixedMeanings,
    /// Terms contradict each other, and are too many to find out which.
    TooManyContradictingTerms,
    /// An irreflexive property relates a term to itself.
    IrreflexiveProperty,
    /// A statement with an asymmetric property holds in both directions.
    AsymmetricProperty,
    /// A statement holds with two disjoint properties, stated in pairs or in a list.
    DisjointProperties,
    /// A term is in two disjoint classes, stated in pairs or in a list.
    DisjointClasses,
    /// A term is in a class and in its complement.
    ComplementClasses,
    /// A term is in the class without members.
    MemberOfNothing,
    /// A statement is denied by a negative property assertion.
    NegativeAssertion,
    /// A term has a value where a restriction allows at most 0.
    MaximumCardinality,
    /// OWL needs a list, and an item or the rest of it is missing.
    IncompleteList,
    /// OWL needs a list, and an item has several values, or several items follow it.
    AmbiguousList,
    /// OWL needs a list, and it comes back to one of its own items.
    CyclicList,
    /// A literal is too large to check.
    UncheckedLiteral,
    /// A list is longer than this engine can use.
    UnusedLongList,
}
impl FindingKind {
    /// Whether it is about terms that would be equal.
    pub(crate) const fn is_about_equal_terms(self) -> bool {
        matches!(
            self,
            Self::EqualButStatedDifferent
                | Self::EqualLiteralsWithDifferentValues
                | Self::EqualTermsWithFixedMeanings
                | Self::TooManyContradictingTerms
        )
    }
    /// Every kind.
    pub const ALL: [Self; 22] = [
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
        Self::IncompleteList,
        Self::AmbiguousList,
        Self::CyclicList,
        Self::UncheckedLiteral,
        Self::UnusedLongList,
    ];
    /// Of a list that the rules cannot use.
    pub(crate) const fn of_list(reason: MalformedList) -> Self {
        match reason {
            MalformedList::Incomplete => Self::IncompleteList,
            MalformedList::Ambiguous => Self::AmbiguousList,
            MalformedList::Cyclic => Self::CyclicList,
            MalformedList::TooLong => Self::UnusedLongList,
        }
    }
    const fn is_about_a_list(self) -> bool {
        matches!(
            self,
            Self::IncompleteList | Self::AmbiguousList | Self::CyclicList | Self::UnusedLongList
        )
    }
    /// How many findings of this kind there are, for the summary.
    pub(crate) fn counted(self, count: u64) -> String {
        let (one, many, rest) = match self {
            Self::IllTypedLiteral => ("literal", "literals", "without a valid lexical form"),
            Self::LiteralOutsideDatatype => ("literal", "literals", "outside a required datatype"),
            Self::DatatypeAsValue => ("datatype", "datatypes", "used as a literal value"),
            Self::FalseDatatypeInclusion => (
                "false subclass statement",
                "false subclass statements",
                "between datatypes",
            ),
            Self::EmptyValueIntersection => (
                "resource",
                "resources",
                "in datatypes without a common value",
            ),
            Self::EqualButStatedDifferent => {
                ("equality", "equalities", "of terms stated to be different")
            }
            Self::EqualLiteralsWithDifferentValues => (
                "equality",
                "equalities",
                "of literals with different values",
            ),
            Self::EqualTermsWithFixedMeanings => (
                "equality",
                "equalities",
                "of terms with a fixed meaning of their own",
            ),
            Self::TooManyContradictingTerms => (
                "set",
                "sets",
                "of equal terms with a contradiction and too many terms to resolve it",
            ),
            Self::IrreflexiveProperty => (
                "statement",
                "statements",
                "with an irreflexive property and one term on both sides",
            ),
            Self::AsymmetricProperty => (
                "statement",
                "statements",
                "with an asymmetric property in both directions",
            ),
            Self::DisjointProperties => ("statement", "statements", "with two disjoint properties"),
            Self::DisjointClasses => ("member", "members", "of two disjoint classes"),
            Self::ComplementClasses => ("member", "members", "of a class and of its complement"),
            Self::MemberOfNothing => ("member", "members", "of owl:Nothing"),
            Self::NegativeAssertion => (
                "statement",
                "statements",
                "denied by a negative property assertion",
            ),
            Self::MaximumCardinality => ("value", "values", "where a restriction allows none"),
            Self::IncompleteList => ("OWL list", "OWL lists", "with a missing item or end"),
            Self::AmbiguousList => (
                "OWL list",
                "OWL lists",
                "with several values or next items in one place",
            ),
            Self::CyclicList => ("OWL list", "OWL lists", "without an end"),
            Self::UncheckedLiteral => ("literal", "literals", "too large to check"),
            Self::UnusedLongList => ("OWL list", "OWL lists", "too long to use"),
        };
        format!("{count} {} {rest}", if count == 1 { one } else { many })
    }
    /// What one finding is called, as in the Data Quality Ontology.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::IllTypedLiteral => "Invalid literal",
            Self::LiteralOutsideDatatype => "Value outside its datatype",
            Self::DatatypeAsValue => "Datatype used as a value",
            Self::FalseDatatypeInclusion => "False inclusion of datatypes",
            Self::EmptyValueIntersection => "Datatypes without a common value",
            Self::EqualButStatedDifferent => "Both the same and different",
            Self::EqualLiteralsWithDifferentValues => "Equal literals with different values",
            Self::EqualTermsWithFixedMeanings => "Equal terms with fixed meanings",
            Self::TooManyContradictingTerms => "Contradictions not resolved",
            Self::IrreflexiveProperty => "Related to itself by an irreflexive property",
            Self::AsymmetricProperty => "Asymmetric property in both directions",
            Self::DisjointProperties => "Properties that exclude each other share a pair",
            Self::DisjointClasses => "Member of classes that exclude each other",
            Self::ComplementClasses => "Member of a class and its opposite",
            Self::MemberOfNothing => "Member of the empty class",
            Self::NegativeAssertion => "Denied statement holds",
            Self::MaximumCardinality => "Value where none is allowed",
            Self::IncompleteList | Self::AmbiguousList | Self::CyclicList => "Malformed list",
            Self::UncheckedLiteral => "Literal not checked",
            Self::UnusedLongList => "Statement without effect",
        }
    }
    /// Whether the data is wrong, and not only unchecked.
    #[must_use]
    pub const fn is_violation(self) -> bool {
        !matches!(self, Self::UncheckedLiteral | Self::UnusedLongList)
    }
    /// Whether the facts of the finding contradict each other by an inconsistency rule.
    /// All of them stay, and nothing that follows from them is left out.
    pub(crate) const fn is_kept(self) -> bool {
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
pub(crate) struct Finding {
    pub graph: GraphId,
    pub kind: FindingKind,
    /// The triple that shows the problem, if one does.
    pub statement: Option<[Id; 3]>,
    /// The literal or resource with the problem. For facts that contradict each other,
    /// what the statement contradicts: a class, a property, a restriction or a negative
    /// assertion, or else the object of the statement.
    pub member: Id,
    /// The term that the statement would make equal to the member.
    pub other: Option<Id>,
    /// The datatypes that conflict with it.
    pub datatypes: RdfMappedDatatypeSet,
}
/// Terms with a problem that the statement of a finding does not show itself.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum HiddenTerms<T> {
    /// The two terms that the statement would make equal.
    Equal([T; 2]),
    /// The literal inside a triple term of the statement.
    Literal(T),
}
impl<T> HiddenTerms<T> {
    pub(crate) fn try_map<U, E>(
        self,
        mut change: impl FnMut(T) -> Result<U, E>,
    ) -> Result<HiddenTerms<U>, E> {
        Ok(match self {
            Self::Equal([a, b]) => HiddenTerms::Equal([change(a)?, change(b)?]),
            Self::Literal(literal) => HiddenTerms::Literal(change(literal)?),
        })
    }
}

impl Finding {
    /// Facts that match an inconsistency rule. Where a rule is symmetric, both of its
    /// matches are the same finding.
    pub fn of_violation(graph: GraphId, violation: &OwlViolation<Id>) -> Self {
        use OwlContradictionRuleId as R;
        use OwlInconsistencyRule::{Fixed, Pair};
        let statement = *violation.statement();
        let [s, p, o] = statement;
        let member = violation.contradicted().copied().unwrap_or(o);
        let (kind, statement, member) = match violation.rule {
            // Without representatives the first one is an ordinary rule.
            Fixed(R::EqDiff1) | Pair(OwlPairRule::EqDiff2 | OwlPairRule::EqDiff3) => {
                (FindingKind::EqualButStatedDifferent, statement, member)
            }
            Fixed(R::PrpIrp) => (FindingKind::IrreflexiveProperty, statement, member),
            Fixed(R::PrpAsyp) => {
                let statement = statement.min([o, p, s]);
                (FindingKind::AsymmetricProperty, statement, statement[2])
            }
            Fixed(R::PrpPdw) | Pair(OwlPairRule::PrpAdp) => {
                let [p, member] = [p.min(member), p.max(member)];
                (FindingKind::DisjointProperties, [s, p, o], member)
            }
            Fixed(R::CaxDw | R::ClsCom) | Pair(OwlPairRule::CaxAdc) => {
                let [o, member] = [o.min(member), o.max(member)];
                let kind = if violation.rule == Fixed(R::ClsCom) {
                    FindingKind::ComplementClasses
                } else {
                    FindingKind::DisjointClasses
                };
                (kind, [s, p, o], member)
            }
            Fixed(R::ClsNothing2) => (FindingKind::MemberOfNothing, statement, member),
            Fixed(R::PrpNpa1 | R::PrpNpa2) => (FindingKind::NegativeAssertion, statement, member),
            Fixed(R::ClsMaxc1 | R::ClsMaxqc1 | R::ClsMaxqc2) => {
                (FindingKind::MaximumCardinality, statement, member)
            }
        };
        Self {
            graph,
            kind,
            statement: Some(statement),
            member,
            other: None,
            datatypes: RdfMappedDatatypeSet::EMPTY,
        }
    }
    /// A list that the rules cannot use. The statement leads to its start.
    pub fn of_list(graph: GraphId, statement: [Id; 3], reason: MalformedList) -> Self {
        Self {
            graph,
            kind: FindingKind::of_list(reason),
            member: statement[2],
            other: None,
            statement: Some(statement),
            datatypes: RdfMappedDatatypeSet::EMPTY,
        }
    }
    pub fn terms(&self) -> impl Iterator<Item = Id> + use<> {
        let statement = self.statement.into_iter().flatten();
        let members = [Some(self.member), self.other, self.graph.name()];
        statement.chain(members.into_iter().flatten())
    }
    /// What the finding is about. Without a statement it is the member itself.
    pub fn focus(&self) -> Id {
        self.statement.map_or(self.member, |[s, _, _]| s)
    }
    /// The property that leads from the focus to the value, if it is an IRI.
    pub fn path(&self) -> Option<FindingPath> {
        match self.statement {
            Some([_, p, _]) => matches!(p.class(), TermClass::Iri | TermClass::ContainerIri)
                .then_some(FindingPath::Term(p)),
            None if self.kind == FindingKind::EmptyValueIntersection => Some(FindingPath::Type),
            None => None,
        }
    }
    /// The object of the statement, so that focus, path and value are a fact. Without a
    /// statement it is the member, unless only its types are wrong.
    pub fn value(&self) -> Option<Id> {
        match self.statement {
            Some([_, _, object]) => Some(object),
            None if self.kind == FindingKind::EmptyValueIntersection => None,
            None => Some(self.member),
        }
    }
    /// The terms with the problem, if the statement does not show them.
    pub fn hidden(&self) -> Option<HiddenTerms<Id>> {
        let [s, _, o] = self.statement?;
        let is_shown = |term| term == s || term == o;
        match self.other {
            Some(other) => {
                let terms = [self.member, other];
                (!terms.into_iter().all(is_shown)).then_some(HiddenTerms::Equal(terms))
            }
            None => {
                let is_literal = matches!(
                    self.kind,
                    FindingKind::IllTypedLiteral
                        | FindingKind::UncheckedLiteral
                        | FindingKind::LiteralOutsideDatatype
                );
                let hidden = is_literal && !is_shown(self.member);
                hidden.then_some(HiddenTerms::Literal(self.member))
            }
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

/// The property that a finding is about.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FindingPath {
    Term(Id),
    /// `rdf:type`, for a finding without a statement.
    Type,
}
impl FindingPath {
    /// `rdf:type` in N-Triples syntax.
    pub const TYPE: &str = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#type>";
}

/// The first findings of a report, violations before others.
#[derive(Clone, Debug, Default)]
pub(crate) struct FirstFindings {
    // bounded: `COUNT` each.
    violations: Vec<Finding>,
    others: Vec<Finding>,
}
impl FirstFindings {
    pub const COUNT: usize = 10;

    /// Add the next finding, in the order of the report.
    pub fn add(&mut self, finding: Finding) {
        let list = if finding.kind.is_violation() {
            &mut self.violations
        } else {
            &mut self.others
        };
        if list.len() < Self::COUNT {
            list.push(finding);
        }
    }
    pub fn into_findings(self) -> Vec<Finding> {
        let all = self.violations.into_iter().chain(self.others);
        all.take(Self::COUNT).collect()
    }
}

/// Distinct findings per kind.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct FindingCounts([u64; FindingKind::ALL.len()]);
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
        // A list has no part in a conflict.
        let conflicts = || self.iter().filter(|(kind, _)| !kind.is_about_a_list());
        let kept = conflicts().filter(|(kind, _)| is_kept(*kind)).count();
        match (kept, conflicts().count() - kept) {
            (_, 0) => "",
            (0, _) => "; conflicting facts were not derived",
            _ => "; some of the conflicting facts were not derived",
        }
    }
    /// Whether some of the data is wrong.
    pub fn violations(&self) -> bool {
        self.iter().any(|(kind, _)| kind.is_violation())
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

#[cfg(test)]
mod tests {
    use super::FindingKind;

    #[test]
    fn one_finding_is_counted_in_the_singular() {
        for kind in FindingKind::ALL {
            let (one, two) = (kind.counted(1), kind.counted(2));
            assert!(one.starts_with("1 ") && two.starts_with("2 "));
            assert_ne!(one[2..], two[2..]);
        }
        let kind = FindingKind::EqualButStatedDifferent;
        assert_eq!(
            kind.counted(1),
            "1 equality of terms stated to be different"
        );
        assert_eq!(
            kind.counted(0),
            "0 equalities of terms stated to be different"
        );
    }
}
