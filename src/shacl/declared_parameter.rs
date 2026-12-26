//! What templates of rules and constraint components take from those who use them.
use super::{IllFormed, ShapeError, values::Values, vocabulary as v};
use crate::sparql_syntax::Variable;
use iri_rfc3987::Iri;
use rdf_structural_model::Term;

/// A parameter with the variable that has its value in the queries.
pub(super) struct DeclaredParameter<'g> {
    pub path: &'g Iri<String>,
    pub variable: Variable,
    pub is_optional: bool,
}
impl<'g> DeclaredParameter<'g> {
    /// Variables that have another meaning.
    const RESERVED: [&str; 6] = ["this", "path", "PATH", "value", "message", "failure"];

    /// Those of a template or a component.
    pub fn all(owner: Values<'g>) -> Result<Vec<Self>, ShapeError> {
        // bounded: by the statements of the owner.
        let mut all: Vec<Self> = Vec::new();
        for declaration in owner.all(v::PARAMETER) {
            let declared = Values {
                id: declaration,
                ..owner
            };
            let error = |reason| owner.ill_formed(v::PARAMETER, reason);
            let path = declared
                .one(v::PATH)?
                .ok_or_else(|| error(IllFormed::Missing))?;
            let Term::Iri(path) = path else {
                return Err(declared.ill_formed(v::PATH, IllFormed::NoIri));
            };
            let name = Self::name(path.as_str());
            let name = name.ok_or_else(|| error(IllFormed::NoParameterName))?;
            if all.iter().any(|known| known.variable.name() == name) {
                return Err(error(IllFormed::Conflict));
            }
            let is_optional = match declared.one(v::OPTIONAL)? {
                Some(value) => declared.boolean(v::OPTIONAL, value)?,
                None => false,
            };
            all.push(Self {
                variable: Variable::new(name.to_owned()),
                path,
                is_optional,
            });
        }
        Ok(all)
    }
    /// The local name of an IRI: the longest one at its end that XML allows, and that does not
    /// follow the first colon. `None` if a variable cannot have it.
    fn name(iri: &str) -> Option<&str> {
        let is_later = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '\u{b7}');
        let start = iri.rfind(|c| !is_later(c)).map_or(0, |place| {
            place + iri[place..].chars().next().map_or(0, char::len_utf8)
        });
        let first_colon = iri.find(':').map(|place| place + 1);
        let mut places = iri[start..]
            .char_indices()
            .map(|(place, c)| (start + place, c));
        let (start, _) = places
            .find(|(place, c)| (c.is_alphabetic() || *c == '_') && Some(*place) != first_colon)?;
        let name = &iri[start..];
        let is_variable = !name.contains(['-', '.']) && !Self::RESERVED.contains(&name);
        is_variable.then_some(name)
    }
}
#[cfg(test)]
mod tests {
    use super::DeclaredParameter;

    #[test]
    fn a_parameter_has_the_local_name_of_its_path() {
        for (iri, name) in [
            ("http://example.org/ns#property", Some("property")),
            ("http://example.org/a/été_2", Some("été_2")),
            ("http://example.org/2nd", Some("nd")),
            ("http://example.org/first-name", None),
            ("http://example.org/this", None),
            ("http://example.org/", None),
            ("urn:x:name", Some("name")),
            ("urn:name", Some("ame")),
        ] {
            assert_eq!(DeclaredParameter::name(iri), name, "{iri}");
        }
    }
}
