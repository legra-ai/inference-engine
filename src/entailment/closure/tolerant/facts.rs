//! What always holds between the datatypes of a map.
use super::Rdfs12Finding;
use crate::{entailment::values::ValueCatalogue, reasoning::Review};
use rdf_reasoning::RdfMappedDatatypeSet;

/// The mapped datatypes as terms, with what holds between them.
pub(super) struct DatatypeFacts<'a, T> {
    pub catalogue: &'a ValueCatalogue<T>,
    subclass: T,
    /// For each class of the catalogue, the datatypes that contain its values.
    // bounded: one set per mapped datatype.
    includes: Vec<RdfMappedDatatypeSet>,
    /// For each class, the datatypes of which every literal in the source has a
    /// value in it.
    // bounded: one set per mapped datatype.
    pub certain: Vec<RdfMappedDatatypeSet>,
}
impl<'a, T: Clone + Eq> DatatypeFacts<'a, T> {
    /// `unvalued` holds the datatypes of source literals without a known value.
    pub fn new(
        catalogue: &'a ValueCatalogue<T>,
        subclass: T,
        unvalued: RdfMappedDatatypeSet,
    ) -> Self {
        let includes: Vec<_> = catalogue
            .classes
            .iter()
            .map(|(datatype, _)| catalogue.entailed([*datatype].into_iter().collect()))
            .collect();
        let certain = catalogue
            .classes
            .iter()
            .map(|(superset, _)| {
                catalogue
                    .classes
                    .iter()
                    .zip(&includes)
                    .filter(|((subset, _), includes)| {
                        includes.contains(*superset) && !unvalued.contains(*subset)
                    })
                    .map(|((subset, _), _)| *subset)
                    .collect()
            })
            .collect();
        Self {
            catalogue,
            subclass,
            includes,
            certain,
        }
    }
    pub fn class(&self, term: &T) -> Option<usize> {
        let mut classes = self.catalogue.classes.iter();
        classes.position(|(_, class)| class == term)
    }
    /// Which tuples `Guard` has to see.
    pub fn review(&self) -> Review<T> {
        let classes = self.catalogue.classes.iter().zip(&self.certain);
        Review {
            rdf_type: self.catalogue.rdf_type.clone(),
            subclass: self.subclass.clone(),
            classes: classes
                .map(|((_, class), certain)| (class.clone(), *certain))
                .collect(),
            map: self.catalogue.map,
        }
    }
    /// The finding for a tuple about two mapped datatypes, if it is false.
    pub fn refute(&self, [subject, predicate, object]: &[T; 3]) -> Option<Rdfs12Finding<T>> {
        let is_typing = *predicate == self.catalogue.rdf_type;
        if !is_typing && *predicate != self.subclass {
            return None;
        }
        let (object, subject) = (self.class(object)?, self.class(subject)?);
        let datatype = |class: usize| self.catalogue.classes[class].0;
        if is_typing {
            return Some(Rdfs12Finding::DatatypeAsValue {
                member: datatype(subject),
                datatype: datatype(object),
            });
        }
        let superset = datatype(object);
        (!self.includes[subject].contains(superset)).then(|| {
            Rdfs12Finding::FalseDatatypeInclusion {
                subset: datatype(subject),
                superset,
            }
        })
    }
}
