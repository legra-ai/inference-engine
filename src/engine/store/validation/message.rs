//! What a result says if its shape has no message.
use super::{ShapeResult, results::Violation};
use crate::{
    engine::store::EncodedTerm,
    shacl::{QueryKind, ReadablePath},
};
use rdf_structural_model::Term;
use shacl_structural_model::{Closedness, Component, ShaclPath};
use std::fmt::Display;

impl ShapeResult {
    /// Why the constraint does not hold.
    pub fn reason(&self) -> String {
        let compared = |relation: &str, limit: &Term| {
            let limit = Self::text(limit);
            format!("The value is not {relation} {limit}, or cannot be compared with it.")
        };
        let constraint = match self.constraint() {
            Violation::Core(constraint) => constraint,
            Violation::Query(query) => {
                return match self.calculated_shape() {
                    Some(shape) => format!("The value does not conform to the shape <{shape}>."),
                    None => Self::of_query(query.body.kind()).to_owned(),
                };
            }
        };
        match constraint {
            Component::Class(classes) => {
                let classes = Self::listed(classes.iter().map(|class| format!("<{class}>")));
                format!("The value is no instance of {classes}.")
            }
            Component::RootClass(classes) => {
                let classes = Self::listed(classes.iter().map(|class| format!("<{class}>")));
                format!("The value is neither {classes} nor a subclass.")
            }
            Component::Datatype(datatypes) => {
                let datatypes = Self::listed(datatypes.iter().map(|iri| format!("<{iri}>")));
                format!("The value is no valid literal of {datatypes}.")
            }
            Component::NodeKind(kinds) => {
                let name = |iri: &'static str| iri.replace("http://www.w3.org/ns/shacl#", "sh:");
                let kinds = Self::listed(kinds.iter().map(|kind| name(kind.as_iri())));
                format!("The value is not of the kind {kinds}.")
            }
            Component::MinCount(count) => match count.to_string().as_str() {
                "1" => "There is no value.".to_owned(),
                count => format!("There are fewer than {count} values."),
            },
            Component::MaxCount(count) => match count.to_string().as_str() {
                "0" => "There is a value, and none is allowed.".to_owned(),
                "1" => "There is more than 1 value.".to_owned(),
                count => format!("There are more than {count} values."),
            },
            Component::MinExclusive(limit) => compared("greater than", limit),
            Component::MinInclusive(limit) => compared("at least", limit),
            Component::MaxExclusive(limit) => compared("less than", limit),
            Component::MaxInclusive(limit) => compared("at most", limit),
            Component::MinLength(count) => {
                format!("The value has fewer characters than {count}, or is a node without a text.")
            }
            Component::MaxLength(count) => {
                format!("The value has more characters than {count}, or is a node without a text.")
            }
            Component::Pattern { pattern, .. } => {
                let flags = match pattern.flags() {
                    "" => String::new(),
                    flags => format!(" with the flags {flags}"),
                };
                format!(
                    "The value does not match the pattern {}{flags}.",
                    pattern.pattern()
                )
            }
            Component::HasValue(value) => {
                format!("The value {} is missing.", Self::text(value))
            }
            Component::In(_) => "The value is not in the list of allowed values.".to_owned(),
            Component::LanguageIn(ranges) => {
                let ranges = Self::listed(ranges.iter().map(|range| range.as_str()));
                format!("The value is no text in the language {ranges}.")
            }
            Component::UniqueLang(_) => "Several values are in the same language.".to_owned(),
            Component::Equals(path) => {
                let path = ReadablePath(path);
                format!("The value is not a value of both the path of the shape and {path}.")
            }
            Component::SubsetOf(path) => {
                format!("The value is no value of {}.", ReadablePath(path))
            }
            Component::SingleLine(_) => "The value has a line break.".to_owned(),
            Component::MinListLength(count) => {
                format!("The value is no list with at least {count} members.")
            }
            Component::MaxListLength(count) => {
                format!("The value is no list with at most {count} members.")
            }
            Component::UniqueMembers(true) => {
                "The value is no list, or has a member more than once.".to_owned()
            }
            Component::UniqueMembers(false) => "The value is no list.".to_owned(),
            Component::MemberShape(shape) => format!(
                "The value is no list, or has a member that does not conform to the shape {}.",
                Self::name(shape)
            ),
            Component::SomeValue(shape) => {
                format!("No value conforms to the shape {}.", Self::name(shape))
            }
            Component::Disjoint(path) => {
                format!("The value is a value of {}, too.", ReadablePath(path))
            }
            Component::LessThan(path) => Self::not_before("less than", path),
            Component::LessThanOrEquals(path) => Self::not_before("at most", path),
            Component::Node(shape) => {
                format!(
                    "The value does not conform to the shape {}.",
                    Self::name(shape)
                )
            }
            Component::Not(shape) => {
                format!(
                    "The value conforms to the shape {}, and must not.",
                    Self::name(shape)
                )
            }
            Component::And(_) => "The value does not conform to all shapes of the list.".to_owned(),
            Component::Or(_) => "The value conforms to no shape of the list.".to_owned(),
            Component::Xone(_) => {
                "The value does not conform to exactly one shape of the list.".to_owned()
            }
            Component::QualifiedValueShape {
                shape,
                min_count,
                max_count,
                ..
            } => {
                let (relation, count) = match (min_count, max_count) {
                    (Some(least), _) => ("Fewer", least.to_string()),
                    (None, Some(most)) => ("More", most.to_string()),
                    (None, None) => unreachable!("the reader gives each limit"),
                };
                let (values, shape) = match count.as_str() {
                    "1" => ("value conforms", Self::name(shape)),
                    _ => ("values conform", Self::name(shape)),
                };
                format!("{relation} than {count} {values} to the shape {shape}.")
            }
            Component::UniqueValuesFor(names) => {
                let names = names.iter().map(|name| format!("<{name}>"));
                // bounded: by the statements of the shape.
                let names = names.collect::<Vec<_>>().join(" and ");
                format!("Another target node of the shape has the same values for {names}.")
            }
            Component::ReifierShape {
                shape,
                reification_required,
            } => {
                let shape = Self::name(shape);
                let missing = match reification_required {
                    Some(true) => "The statement with the value has no reifier, or one",
                    _ => "The statement with the value has a reifier",
                };
                format!("{missing} that does not conform to the shape {shape}.")
            }
            Component::Closed {
                closedness: Closedness::ByTypes,
                ..
            } => "No type of the node allows this property.".to_owned(),
            Component::Closed { .. } => {
                "The shape is closed and does not allow this property.".to_owned()
            }
            other => unreachable!("the reader refuses {other:?}"),
        }
    }
    const fn of_query(kind: QueryKind) -> &'static str {
        match kind {
            QueryKind::Solutions => "The query of the constraint has a solution for the node.",
            QueryKind::Values => "The query of the constraint says no for the value.",
            QueryKind::Expression => "The expression does not give true for the value.",
            QueryKind::NodeShapes => "The value does not conform to a shape of the expression.",
        }
    }
    fn not_before(relation: &str, path: &ShaclPath) -> String {
        let path = ReadablePath(path);
        format!("The value is not {relation} each value of {path}, or cannot be compared with it.")
    }
    /// A blank node has no name that says anything to a reader.
    fn name(shape: &Term) -> String {
        match shape {
            Term::Iri(iri) => format!("<{iri}>"),
            _ => "that the constraint has".to_owned(),
        }
    }
    fn text(term: &Term) -> String {
        EncodedTerm::text_of(term).unwrap_or_else(|_| "of the shape".to_owned())
    }
    /// The first names of a list, of which any would do.
    fn listed(names: impl ExactSizeIterator<Item = impl Display>) -> String {
        const SHOWN: usize = 5;
        let others = names.len().saturating_sub(SHOWN);
        // bounded: `SHOWN`.
        let names: Vec<_> = names.take(SHOWN).map(|name| name.to_string()).collect();
        let names = names.join(" or ");
        match others {
            0 => names,
            others => format!("{names} or {others} others"),
        }
    }
}
