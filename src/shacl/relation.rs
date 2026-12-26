//! Constraints about languages, about other properties of the focus node, and about all
//! statements of a value.
use super::{
    Constraint, IllFormed, ShapeError, annotation::Declared, values::Values, vocabulary as v,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use shacl_structural_model::{Closedness, Component, LanguageTag, ShaclPath};

type OfPath = fn(ShaclPath) -> Constraint;
/// The constraint, and whether only a property shape can have it.
const PAIRS: [(&str, OfPath, bool); 5] = [
    (v::SUBSET_OF, Component::SubsetOf, false),
    (v::EQUALS, Component::Equals, false),
    (v::DISJOINT, Component::Disjoint, false),
    (v::LESS_THAN, Component::LessThan, true),
    (v::LESS_THAN_OR_EQUALS, Component::LessThanOrEquals, true),
];

impl<'g> Values<'g> {
    /// What only a property shape can have.
    pub fn needs_path(self, property: &str) -> Result<(), ShapeError> {
        if self.all(v::PATH).next().is_none() {
            return Err(self.ill_formed(property, IllFormed::OnlyForProperties));
        }
        Ok(())
    }
    /// Whether this is `true`, and no other literal, as the W3C cases have it for `"1"`.
    pub fn flag(self, property: &str) -> Result<bool, ShapeError> {
        let Some(value) = self.one(property)? else {
            return Ok(false);
        };
        self.boolean(property, value)?;
        Ok(self.typed(value, v::XSD_BOOLEAN) == Some("true"))
    }
    pub fn relations(self) -> Result<Vec<Declared<'g>>, ShapeError> {
        // bounded: by the statements of the shape, as all here.
        let mut found = Vec::new();
        if let Some(list) = self.one(v::LANGUAGE_IN)? {
            let ranges = self.list(v::LANGUAGE_IN, list)?.into_iter();
            let ranges = ranges.map(|range| {
                let range = self.typed(range, v::XSD_STRING);
                range
                    .and_then(|range| LanguageTag::try_new(range).ok())
                    .ok_or_else(|| self.ill_formed(v::LANGUAGE_IN, IllFormed::NotA("language tag")))
            });
            let constraint = Component::LanguageIn(ranges.collect::<Result<_, _>>()?);
            found.push(Declared::once(v::LANGUAGE_IN, constraint));
        }
        if self.flag(v::SINGLE_LINE)? {
            let constraint = Component::SingleLine(true);
            found.push(Declared::once(v::SINGLE_LINE, constraint));
        }
        if self.all(v::UNIQUE_MEMBERS).next().is_some() {
            // Even with `false` the value has to be a list.
            let constraint = Component::UniqueMembers(self.flag(v::UNIQUE_MEMBERS)?);
            found.push(Declared::once(v::UNIQUE_MEMBERS, constraint));
        }
        if self.flag(v::UNIQUE_LANG)? {
            let constraint = Component::UniqueLang(true);
            found.push(Declared::once(v::UNIQUE_LANG, constraint));
        }
        if self.all(v::UNIQUE_LANG).next().is_some() {
            self.needs_path(v::UNIQUE_LANG)?;
        }
        for (property, constraint, needs_path) in PAIRS {
            for path in self.all(property) {
                if needs_path {
                    self.needs_path(property)?;
                }
                let constraint = constraint(self.property_path(property, path)?);
                found.push(Declared::by(property, path, constraint));
            }
        }
        found.extend(self.closed()?);
        Ok(found)
    }
    /// The constraint has all properties that a value can have whatever its types are, those of the
    /// property shapes included.
    fn closed(self) -> Result<Option<Declared<'g>>, ShapeError> {
        let Some(value) = self.one(v::CLOSED)? else {
            return Ok(None);
        };
        let closedness = if v::is(value, v::BY_TYPES) {
            Closedness::ByTypes
        } else if self.boolean(v::CLOSED, value)? {
            Closedness::Closed
        } else {
            return Ok(None);
        };
        // bounded: by the statements of the shapes graph.
        let mut allowed: Vec<Iri<String>> = Vec::new();
        if let Some(list) = self.one(v::IGNORED)? {
            for property in self.list(v::IGNORED, list)? {
                allowed.push(self.iri(v::IGNORED, property)?);
            }
        }
        if closedness == Closedness::ByTypes {
            let rdf_type = Iri::parse(v::TYPE).expect("the vocabulary has valid names");
            allowed.push(rdf_type.to_owned());
        }
        let own = self.all(v::PROPERTY);
        for shape in own.filter(|_| closedness == Closedness::Closed) {
            let paths = self.graph.objects(shape, v::PATH);
            allowed.extend(paths.filter_map(|path| match path {
                Term::Iri(iri) => Some(iri.clone()),
                _ => None,
            }));
        }
        let constraint = Component::Closed {
            closedness,
            ignored_properties: allowed,
        };
        Ok(Some(Declared::once(v::CLOSED, constraint).with(v::IGNORED)))
    }
}
