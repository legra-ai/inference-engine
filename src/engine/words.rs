//! The words for problems, which name no option of the command.
use super::finding::{FindingKind, HiddenTerms};
use crate::reasoning::OverturnedPart;
use rdf_reasoning::RdfMappedDatatypeSet;

impl OverturnedPart {
    /// Why a graph has no conclusions of the rules around the one with this part. The result
    /// has the first of the facts that tell.
    pub(crate) fn sentence(self, rule: &str, is_shacl: bool, facts: usize) -> String {
        let (facts, several) = match facts {
            0 => ("later facts".to_owned(), true),
            1 => ("the fact of this result".to_owned(), false),
            2 => ("the fact of this result and 1 other".to_owned(), true),
            many => {
                let others = many - 1;
                (format!("the fact of this result and {others} others"), true)
            }
        };
        let what = match self {
            Self::Not => {
                let match_it = if several { "match" } else { "matches" };
                format!(
                    "Nothing matched the NOT of {rule} when it ran, and now {facts} {match_it} it"
                )
            }
            Self::Group => format!("A GROUP of {rule} changed after it ran, because of {facts}"),
        };
        let all = if is_shacl { "SHACL" } else { "SPARQL RL" };
        format!(
            "{what}. So a conclusion of the rule can be wrong, and none of the {all} \
             rules was applied to this graph."
        )
    }
}
impl HiddenTerms<String> {
    /// A sentence after that of the kind.
    pub(crate) fn sentence(&self) -> String {
        match self {
            Self::Equal([a, b]) => format!("It makes {a} and {b} equal."),
            Self::Literal(literal) => format!("The literal is {literal}."),
        }
    }
    /// The same for a line about the finding, after the statement.
    pub(crate) fn part(&self) -> String {
        match self {
            Self::Equal([a, b]) => format!("makes {a} and {b} equal"),
            Self::Literal(literal) => format!("has the literal {literal}"),
        }
    }
}
impl FindingKind {
    /// The IRI of the kind. SHACL defines the first, and the EKGF Data Quality Ontology the
    /// others.
    #[must_use]
    pub const fn iri(self) -> &'static str {
        macro_rules! issue {
            ($name:literal) => {
                concat!("https://ekgf.org/ontology/data-quality#", $name)
            };
        }
        match self {
            Self::IllTypedLiteral => "http://www.w3.org/ns/shacl#DatatypeConstraintComponent",
            Self::LiteralOutsideDatatype => issue!("ValueOutsideDatatype"),
            Self::DatatypeAsValue => issue!("DatatypeUsedAsValue"),
            Self::FalseDatatypeInclusion => issue!("FalseDatatypeInclusion"),
            Self::EmptyValueIntersection => issue!("NoCommonDatatypeValue"),
            Self::EqualButStatedDifferent => issue!("SameAndDifferent"),
            Self::EqualLiteralsWithDifferentValues => issue!("EqualLiteralsWithDifferentValues"),
            Self::EqualTermsWithFixedMeanings => issue!("EqualTermsWithFixedMeanings"),
            Self::TooManyContradictingTerms => issue!("UnresolvedContradictions"),
            Self::IrreflexiveProperty => issue!("IrreflexivePropertyWithSelf"),
            Self::AsymmetricProperty => issue!("AsymmetricPropertyBothWays"),
            Self::DisjointProperties => issue!("DisjointPropertiesSharePair"),
            Self::DisjointClasses => issue!("MemberOfDisjointClasses"),
            Self::ComplementClasses => issue!("MemberOfClassAndComplement"),
            Self::MemberOfNothing => issue!("MemberOfNothing"),
            Self::NegativeAssertion => issue!("DeniedStatementHolds"),
            Self::MaximumCardinality => issue!("ValueWhereNoneAllowed"),
            Self::IncompleteList | Self::AmbiguousList | Self::CyclicList => {
                issue!("MalformedList")
            }
            Self::UncheckedLiteral => issue!("UncheckedLiteral"),
            Self::UnusedLongList => issue!("StatementWithoutEffect"),
        }
    }
    pub(crate) fn sentence(self, datatypes: RdfMappedDatatypeSet) -> String {
        // bounded: the finite datatype catalogue.
        let names: Vec<_> = datatypes
            .iter()
            .map(|datatype| format!("<{}>", datatype.iri()))
            .collect();
        let names = names.join(", ");
        let fixed = match self {
            Self::IllTypedLiteral => return format!("The lexical form is not valid for {names}."),
            Self::LiteralOutsideDatatype => {
                return format!("The value is required to be in {names}, but is not in it.");
            }
            Self::DatatypeAsValue => return format!("A datatype is typed as a value of {names}."),
            Self::FalseDatatypeInclusion => {
                return format!(
                    "The datatype is stated to be a subclass of {names}, which lacks some of its \
                     values."
                );
            }
            Self::EmptyValueIntersection => {
                return format!("The resource is in datatypes without a common value: {names}.");
            }
            Self::UncheckedLiteral => {
                return format!("The literal is too large to check against {names}.");
            }
            Self::IncompleteList => {
                "An item or the rest of the list is missing, so the list was not used."
            }
            Self::AmbiguousList => {
                "An item of the list has several values, or several items follow it, so the list \
                 was not used."
            }
            Self::CyclicList => "The list comes back to one of its own items, so it was not used.",
            Self::UnusedLongList => {
                "The list has more than 32 properties, which is not supported, so it was not used."
            }
            Self::EqualButStatedDifferent => {
                "The statement makes two terms equal that are stated to be different."
            }
            Self::EqualLiteralsWithDifferentValues => {
                "The statement makes two literals with different values equal."
            }
            Self::EqualTermsWithFixedMeanings => {
                "The statement makes two terms equal that each have a fixed meaning in RDF."
            }
            Self::TooManyContradictingTerms => {
                "The statement is one of many that make terms equal and contradict each other. \
                 They are too many to find out which within the memory limit, so none of these \
                 terms are made equal."
            }
            Self::IrreflexiveProperty => {
                "The property is irreflexive, so it cannot relate a term to itself."
            }
            Self::AsymmetricProperty => {
                "The property is asymmetric, but the statement holds in both directions."
            }
            Self::DisjointProperties => {
                "The statement also holds with the property of the source constraint, which is \
                 disjoint with this one."
            }
            Self::DisjointClasses => {
                "The term is also in the class of the source constraint, which is disjoint with \
                 this one."
            }
            Self::ComplementClasses => {
                "The term is also in the class of the source constraint, which is the complement \
                 of this one."
            }
            Self::MemberOfNothing => "No term can be in owl:Nothing.",
            Self::NegativeAssertion => {
                "The source constraint is a negative property assertion that denies the statement."
            }
            Self::MaximumCardinality => {
                "The term is in the class of the source constraint, whose members have no such \
                 value."
            }
        };
        fixed.to_owned()
    }
}
