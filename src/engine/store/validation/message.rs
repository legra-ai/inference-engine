//! What a result says if its shape has no message.
use super::ShapeResult;
use crate::engine::store::EncodedTerm;
use rdf_structural_model::Term;
use shacl_structural_model::Component;
use std::fmt::Display;

impl ShapeResult {
    /// Why the constraint does not hold.
    pub fn reason(&self) -> String {
        let compared = |relation: &str, limit: &Term| {
            let limit = Self::text(limit);
            format!("The value is not {relation} {limit}, or cannot be compared with it.")
        };
        match self.constraint() {
            Component::Class(classes) => {
                let classes = Self::listed(classes.iter().map(|class| format!("<{class}>")));
                format!("The value is no instance of {classes}.")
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
            other => unreachable!("the reader refuses {other:?}"),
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
