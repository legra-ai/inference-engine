//! Sets of mapped datatypes: in terms, and as stored.
use crate::reasoning::LiteralRuleSelection;
use rdf_reasoning::{Rdf12Datatype, RdfMappedDatatype, RdfMappedDatatypeSet, RdfSelectedDatatype};
use rdf_structural_model::{RDF_DIR_LANG_STRING, RDF_LANG_STRING, Subject, Term, XSD_STRING};

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

/// The datatypes that some terms mention, by IRI or as the datatype of a literal.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Mentions(pub RdfMappedDatatypeSet);
impl Mentions {
    /// The datatype with this IRI, if any datatype map can contain it.
    pub fn datatype(iri: &str) -> Option<RdfMappedDatatype> {
        if !iri.starts_with(XSD) && !iri.starts_with(RDF) {
            return None;
        }
        Rdf12Datatype::recognize_iri(iri)
            .map(RdfMappedDatatype::Default)
            .or_else(|| RdfSelectedDatatype::from_iri(iri).map(RdfMappedDatatype::Selected))
    }
    /// What an IRI mentions, as a term or as the datatype of a literal.
    pub fn of_iri(iri: &str) -> Self {
        Self(Self::datatype(iri).into_iter().collect())
    }
    /// What the datatype of XSD with this name mentions.
    pub fn of_xsd(name: &str) -> Self {
        Self::of_iri(&format!("{XSD}{name}"))
    }
    /// Whether literals of the datatype are written without or with other syntax.
    pub fn is_default(iri: &str) -> bool {
        [XSD_STRING, RDF_LANG_STRING, RDF_DIR_LANG_STRING].contains(&iri)
    }
    pub fn of(term: &Term<&str>) -> Self {
        let mut mentions = Self::default();
        let mut term = term;
        // Without recursion, as triple terms can be deep.
        loop {
            let iri = match term {
                Term::Iri(iri) => iri.as_str(),
                Term::Literal(literal) => literal.metadata().datatype().as_str(),
                Term::BlankNode(_) => return mentions,
                Term::Triple(triple) => {
                    if let Subject::Iri(iri) = triple.subject() {
                        mentions = mentions.with(Self::of_iri(iri.as_str()));
                    }
                    mentions = mentions.with(Self::of_iri(triple.predicate().as_str()));
                    term = triple.object();
                    continue;
                }
                Term::Extension(never) => match *never {},
            };
            return mentions.with(Self::of_iri(iri));
        }
    }
    pub fn with(self, other: Self) -> Self {
        if other.0.is_subset_of(self.0) {
            return self;
        }
        Self(self.0.iter().chain(other.0.iter()).collect())
    }
    /// Those among `recognized`. The mandatory ones are always recognized and are not part
    /// of a selection.
    pub fn selected_among(self, recognized: RdfMappedDatatypeSet) -> LiteralRuleSelection {
        let both = self
            .0
            .iter()
            .filter(|datatype| recognized.contains(*datatype));
        let selected = both.filter_map(|datatype| match datatype {
            RdfMappedDatatype::Default(_) => None,
            RdfMappedDatatype::Selected(datatype) => Some(datatype),
        });
        selected.fold(LiteralRuleSelection::default(), LiteralRuleSelection::with)
    }

    /// These datatypes and every other that they have consequences for: those that
    /// contain the common values of some of them.
    ///
    /// A graph entails nothing about its own terms with any further datatype, except that
    /// members of `xsd:string` are members of `rdf:PlainLiteral` too. That is left out if
    /// the graph does not have this name: no rule of OWL 2 RL states it, and every
    /// graph with a string would get it.
    pub fn consequential(self) -> Self {
        // Common values lie in some region, and in every datatype of these around it.
        // The tightest such intersection has the most consequences.
        let plain = RdfSelectedDatatype::PlainLiteral;
        let is_named = self.0.contains(RdfMappedDatatype::Selected(plain));
        let known = RdfSelectedDatatype::ALL.into_iter();
        let known = known.filter(|datatype| *datatype != plain || is_named);
        let regions = RdfMappedDatatypeSet::with_defaults(known).regions();
        let entailed = regions
            .iter()
            .map(|region| region.profile().intersection(self.0))
            .filter(|typing| !typing.is_empty())
            .flat_map(|typing| {
                regions
                    .iter()
                    .filter(move |region| region.lies_within(typing))
                    .map(|region| region.profile())
                    .reduce(RdfMappedDatatypeSet::intersection)
            });
        Self(
            entailed
                .flat_map(|set| set.iter())
                .chain(self.0.iter())
                .collect(),
        )
    }

    // Every datatype that a map can contain, one bit each.
    fn catalogue() -> impl Iterator<Item = (u64, RdfMappedDatatype)> {
        RdfMappedDatatypeSet::with_defaults(RdfSelectedDatatype::ALL)
            .iter()
            .enumerate()
            .map(|(index, datatype)| (1 << index, datatype))
    }
    pub fn to_bits(self) -> u64 {
        Self::catalogue()
            .filter(|(_, datatype)| self.0.contains(*datatype))
            .map(|(bit, _)| bit)
            .sum()
    }
    /// The datatypes with bits made by [`Self::to_bits`].
    pub fn from_bits(bits: u64) -> Self {
        let chosen = Self::catalogue().filter(|(bit, _)| bits & bit != 0);
        Self(chosen.map(|(_, datatype)| datatype).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::rdf::TermSyntax;
    #[test]
    fn consequences_include_wider_datatypes_and_common_values() {
        let set = |names: &[&str]| {
            let iris = names.iter().map(|name| format!("{XSD}{name}"));
            Mentions(iris.filter_map(|iri| Mentions::datatype(&iri)).collect())
        };
        assert_eq!(set(&["string"]).consequential(), set(&["string"]));
        let plain = Mentions::of_iri(&format!("{RDF}PlainLiteral"));
        assert_eq!(plain.consequential(), plain);
        let both = set(&["token"]).with(plain).consequential();
        assert_eq!(
            both,
            set(&["token", "normalizedString", "string"]).with(plain)
        );
        let long = set(&["long", "integer", "decimal"]);
        assert_eq!(set(&["long"]).consequential(), long);
        // Only zero is in both.
        let zero = set(&["nonNegativeInteger", "nonPositiveInteger"]).consequential();
        assert!(set(&["byte", "unsignedByte"]).0.is_subset_of(zero.0));
        assert!(!set(&["positiveInteger"]).0.is_subset_of(zero.0));
    }
    #[test]
    fn datatypes_are_found_anywhere_in_a_term() {
        let nested =
            format!("<<( <{XSD}byte> <urn:p> <<( <urn:a> <urn:q> \"1\"^^<{XSD}integer> )>> )>>");
        let names = |text: &str| {
            let mentions = Mentions::of(
                &TermSyntax::new()
                    .term(&mut text.to_owned().into_bytes())
                    .unwrap(),
            );
            let names = mentions.0.iter().map(|d| d.iri().to_owned());
            names.collect::<Vec<_>>()
        };
        let mut found = names(&nested);
        found.sort();
        assert_eq!(found, [format!("{XSD}byte"), format!("{XSD}integer")]);
        assert_eq!(names(&format!("<{RDF}JSON>")), [format!("{RDF}JSON")]);
        assert_eq!(names("\"a\"@en"), [format!("{RDF}langString")]);
        for none in ["<urn:a>", "_:b", "\"1\"^^<urn:d>", &format!("<{RDF}type>")] {
            assert!(names(none).is_empty(), "{none}");
        }
    }
}
