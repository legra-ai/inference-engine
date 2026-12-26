use super::{Constraint, Count, ordered_value::OrderedValue, pattern::TextPattern};
use crate::entailment::LiteralDatatypes;
use iri_rfc3987::Iri;
use rdf_reasoning::{Rdf12Datatype, RdfMappedDatatype, RdfSelectedDatatype};
use rdf_structural_model::{Literal, LiteralFacets, Term};
use shacl_structural_model::{Component, LanguageTag, NamedOrList, NodeKind, NodeKindParameter};
use std::cmp::Ordering;

/// A constraint that depends on nothing but one value: neither on other values nor on
/// facts about it.
///
/// So each distinct value has to be looked at once, however often it occurs.
#[derive(Clone, Debug)]
pub struct ValueTest(Test);

#[derive(Clone, Debug)]
enum Test {
    Datatype(NamedOrList<Iri<String>>),
    NodeKind(NodeKindParameter),
    /// How the value may compare to the limit, which is `None` if nothing can.
    Range(Option<OrderedValue>, [Option<Ordering>; 2]),
    MinLength(Count),
    MaxLength(Count),
    Pattern(TextPattern),
    // bounded: by the statements of the shapes graph.
    LanguageIn(Vec<LanguageTag>),
    SingleLine,
}
impl ValueTest {
    /// `None` for a constraint that depends on more than the value, and for `sh:in` and
    /// `sh:hasValue`, which only ask which term it is.
    #[must_use]
    pub fn of(constraint: &Constraint) -> Option<Self> {
        const LESS: Option<Ordering> = Some(Ordering::Less);
        const EQUAL: Option<Ordering> = Some(Ordering::Equal);
        const GREATER: Option<Ordering> = Some(Ordering::Greater);
        Some(Self(match constraint {
            Component::Datatype(datatypes) => Test::Datatype(datatypes.clone()),
            Component::NodeKind(kinds) => Test::NodeKind(kinds.clone()),
            Component::MinExclusive(limit) => Test::range(limit, [GREATER; 2]),
            Component::MinInclusive(limit) => Test::range(limit, [GREATER, EQUAL]),
            Component::MaxExclusive(limit) => Test::range(limit, [LESS; 2]),
            Component::MaxInclusive(limit) => Test::range(limit, [LESS, EQUAL]),
            Component::MinLength(count) => Test::MinLength(*count),
            Component::MaxLength(count) => Test::MaxLength(*count),
            Component::Pattern { pattern, .. } => Test::Pattern(pattern.clone()),
            Component::LanguageIn(ranges) => Test::LanguageIn(ranges.clone()),
            Component::SingleLine(true) => Test::SingleLine,
            _ => return None,
        }))
    }
    /// Whether the value conforms to the constraint.
    #[must_use]
    pub fn accepts(&self, value: &Term<&str>) -> bool {
        self.0.accepts(value)
    }
}
impl Test {
    fn range(limit: &Term, accepted: [Option<Ordering>; 2]) -> Self {
        let limit = match limit {
            Term::Literal(literal) => OrderedValue::of(&literal.as_ref()),
            _ => None,
        };
        Self::Range(limit, accepted)
    }
    fn accepts(&self, value: &Term<&str>) -> bool {
        match self {
            Self::Datatype(datatypes) => match value {
                Term::Literal(literal) => Self::is_valid(literal, datatypes),
                _ => false,
            },
            Self::NodeKind(kinds) => kinds.iter().any(|kind| Self::is_of_kind(value, *kind)),
            Self::Range(limit, accepted) => match (value, limit) {
                (Term::Literal(literal), Some(limit)) => OrderedValue::of(literal)
                    .and_then(|value| value.compare(limit))
                    .is_some_and(|order| accepted.contains(&Some(order))),
                _ => false,
            },
            Self::MinLength(count) => {
                Self::length(value).is_some_and(|length| count.is_reached_by(length))
            }
            Self::MaxLength(count) => {
                Self::length(value).is_some_and(|length| !count.is_exceeded_by(length))
            }
            Self::Pattern(pattern) => Self::text(value).is_some_and(|text| pattern.matches(text)),
            Self::SingleLine => match value {
                Term::Literal(literal) => {
                    !literal.lexical().contains(['\n', '\u{b}', '\u{c}', '\r'])
                }
                _ => true,
            },
            Self::LanguageIn(ranges) => Self::language(value)
                .is_some_and(|tag| ranges.iter().any(|range| Self::is_in(tag, range.as_str()))),
        }
    }
    fn is_valid(literal: &Literal<&str>, datatypes: &NamedOrList<Iri<String>>) -> bool {
        let iri = literal.metadata().datatype().as_str();
        if !datatypes.iter().any(|known| known.as_str() == iri) {
            return false;
        }
        let known = Rdf12Datatype::recognize_iri(iri)
            .map(RdfMappedDatatype::Default)
            .or_else(|| RdfSelectedDatatype::from_iri(iri).map(RdfMappedDatatype::Selected));
        // Nobody can tell whether a literal of an unknown datatype is valid.
        known.is_none_or(|datatype| {
            LiteralDatatypes::of(datatype, literal.lexical(), usize::MAX).is_certain()
        })
    }
    fn is_of_kind(value: &Term<&str>, kind: NodeKind) -> bool {
        use NodeKind::{
            BlankNode, BlankNodeOrIri, BlankNodeOrLiteral, Iri, IriOrLiteral, Literal, TripleTerm,
        };
        match value {
            Term::Iri(_) => matches!(kind, Iri | BlankNodeOrIri | IriOrLiteral),
            Term::BlankNode(_) => matches!(kind, BlankNode | BlankNodeOrIri | BlankNodeOrLiteral),
            Term::Literal(_) => matches!(kind, Literal | BlankNodeOrLiteral | IriOrLiteral),
            Term::Triple(_) => kind == TripleTerm,
            Term::Extension(never) => match *never {},
        }
    }
    /// What `str` of SPARQL gives. Blank nodes and triple terms have no text.
    fn text<'a>(value: &'a Term<&str>) -> Option<&'a str> {
        match value {
            Term::Iri(iri) => Some(iri.as_str()),
            Term::Literal(literal) => Some(literal.lexical()),
            _ => None,
        }
    }
    fn language<'a>(value: &'a Term<&str>) -> Option<&'a str> {
        let Term::Literal(literal) = value else {
            return None;
        };
        match literal.metadata().facets() {
            LiteralFacets::None => None,
            LiteralFacets::Language(language) | LiteralFacets::Directional { language, .. } => {
                Some(language.as_str())
            }
        }
    }
    /// What `langMatches` of SPARQL says about a language and a basic range.
    fn is_in(language: &str, range: &str) -> bool {
        let (language, range) = (language.as_bytes(), range.as_bytes());
        range == b"*"
            || language.len() >= range.len()
                && language[..range.len()].eq_ignore_ascii_case(range)
                && language.get(range.len()).is_none_or(|next| *next == b'-')
    }
    fn length(value: &Term<&str>) -> Option<u64> {
        Self::text(value).map(|text| text.chars().count() as u64)
    }
}
