//! From the parameters of a shape to its constraints.
use super::{
    Constraint, Count, IllFormed, ShapeError, ShapeProblem, annotation::Declared,
    pattern::TextPattern, values::Values, vocabulary as v,
};
use iri_rfc3987::Iri;
use rdf_structural_model::Term;
use shacl_structural_model::{Component, NamedOrList, NodeKind, NodeKindParameter};

const CLASS: &str = "http://www.w3.org/ns/shacl#class";
const ROOT_CLASS: &str = "http://www.w3.org/ns/shacl#rootClass";
const DATATYPE: &str = "http://www.w3.org/ns/shacl#datatype";
const NODE_KIND: &str = "http://www.w3.org/ns/shacl#nodeKind";
const PATTERN: &str = "http://www.w3.org/ns/shacl#pattern";
const IN: &str = "http://www.w3.org/ns/shacl#in";
const HAS_VALUE: &str = "http://www.w3.org/ns/shacl#hasValue";

type OfTerm = fn(Term) -> Constraint;
type OfCount = fn(Count) -> Constraint;
/// The limits of a range.
const RANGES: [(&str, OfTerm); 4] = [
    (
        "http://www.w3.org/ns/shacl#minExclusive",
        Component::MinExclusive,
    ),
    (
        "http://www.w3.org/ns/shacl#minInclusive",
        Component::MinInclusive,
    ),
    (
        "http://www.w3.org/ns/shacl#maxExclusive",
        Component::MaxExclusive,
    ),
    (
        "http://www.w3.org/ns/shacl#maxInclusive",
        Component::MaxInclusive,
    ),
];
/// How many values there can be, which only a property shape can say.
const CARDINALITIES: [(&str, OfCount); 2] = [
    ("http://www.w3.org/ns/shacl#minCount", Component::MinCount),
    ("http://www.w3.org/ns/shacl#maxCount", Component::MaxCount),
];
const LENGTHS: [(&str, OfCount); 4] = [
    (
        "http://www.w3.org/ns/shacl#minListLength",
        Component::MinListLength,
    ),
    (
        "http://www.w3.org/ns/shacl#maxListLength",
        Component::MaxListLength,
    ),
    ("http://www.w3.org/ns/shacl#minLength", Component::MinLength),
    ("http://www.w3.org/ns/shacl#maxLength", Component::MaxLength),
];

impl<'g> Values<'g> {
    /// All constraints of the shape but its property shapes.
    pub fn constraints(self) -> Result<Vec<Declared<'g>>, ShapeError> {
        // bounded: by the statements of the shape, as all here.
        let mut found = Vec::new();
        for class in self.all(CLASS) {
            let constraint = Component::Class(self.names(CLASS, class)?);
            found.push(Declared::by(CLASS, class, constraint));
        }
        for class in self.all(ROOT_CLASS) {
            let constraint = Component::RootClass(self.names(ROOT_CLASS, class)?);
            found.push(Declared::by(ROOT_CLASS, class, constraint));
        }
        for names in self.all(v::UNIQUE_VALUES) {
            let constraint = Component::UniqueValuesFor(self.names(v::UNIQUE_VALUES, names)?);
            found.push(Declared::by(v::UNIQUE_VALUES, names, constraint));
        }
        if let Some(datatype) = self.one(DATATYPE)? {
            let constraint = Component::Datatype(self.names(DATATYPE, datatype)?);
            found.push(Declared::once(DATATYPE, constraint));
        }
        if let Some(kind) = self.one(NODE_KIND)? {
            let constraint = Component::NodeKind(self.node_kind(kind)?);
            found.push(Declared::once(NODE_KIND, constraint));
        }
        for (property, constraint) in CARDINALITIES {
            if let Some(count) = self.count(property)? {
                if self.all(v::PATH).next().is_none() {
                    return Err(self.ill_formed(property, IllFormed::OnlyForProperties));
                }
                found.push(Declared::once(property, constraint(count)));
            }
        }
        for (property, constraint) in RANGES {
            if let Some(value) = self.one(property)? {
                self.literal(property, value)?;
                found.push(Declared::once(property, constraint(value.clone())));
            }
        }
        for (property, constraint) in LENGTHS {
            if let Some(count) = self.count(property)? {
                found.push(Declared::once(property, constraint(count)));
            }
        }
        found.extend(self.pattern()?);
        for value in self.all(HAS_VALUE) {
            let constraint = Component::HasValue(value.clone());
            found.push(Declared::by(HAS_VALUE, value, constraint));
        }
        if let Some(list) = self.one(IN)? {
            let members = self.list(IN, list)?;
            let constraint = Component::In(members.into_iter().cloned().collect());
            found.push(Declared::once(IN, constraint));
        }
        Ok(found)
    }
    fn pattern(self) -> Result<Option<Declared<'g>>, ShapeError> {
        let flags = self.string(v::FLAGS)?;
        let Some(pattern) = self.string(PATTERN)? else {
            return flags.map_or(Ok(None), |_| {
                Err(self.ill_formed(v::FLAGS, IllFormed::FlagsAlone))
            });
        };
        let pattern = TextPattern::try_new(pattern, flags.unwrap_or_default());
        let pattern = pattern.map_err(|error| self.error(PATTERN, ShapeProblem::Pattern(error)))?;
        let constraint = Component::Pattern {
            pattern,
            flags: None,
        };
        Ok(Some(Declared::once(PATTERN, constraint).with(v::FLAGS)))
    }
    /// One IRI, or a list of them of which one has to hold.
    fn names(self, property: &str, value: &Term) -> Result<NamedOrList<Iri<String>>, ShapeError> {
        if !matches!(value, Term::BlankNode(_)) {
            return self.iri(property, value).map(NamedOrList::One);
        }
        let Some(value) = self.all(property).find(|known| *known == value) else {
            return Err(self.ill_formed(property, IllFormed::NoList));
        };
        let members = self.list(property, value)?.into_iter();
        let members: Result<_, _> = members.map(|member| self.iri(property, member)).collect();
        members.map(NamedOrList::List)
    }
    fn node_kind(self, value: &Term) -> Result<NodeKindParameter, ShapeError> {
        let kind = |iri: &Iri<String>| {
            NodeKind::from_iri(iri.as_str())
                .map_err(|_| self.ill_formed(NODE_KIND, IllFormed::NoNodeKind))
        };
        match self.names(NODE_KIND, value)? {
            NamedOrList::One(iri) => kind(&iri).map(NodeKindParameter::from),
            NamedOrList::List(members) => {
                let kinds: Result<Vec<_>, _> = members.iter().map(kind).collect();
                NodeKindParameter::try_list(kinds?)
                    .map_err(|_| self.ill_formed(NODE_KIND, IllFormed::NoNodeKind))
            }
        }
    }
}
