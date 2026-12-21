use super::ValueModelError;
use crate::reasoning::ReasoningStore;
use rdf_reasoning::{RdfMappedDatatype, RdfMappedDatatypeSet, RdfValueCapacity, RdfValueRegion};

pub(in crate::entailment) const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

/// One datatype map resolved into the attempt's term domain, with its regions.
///
/// bounded: one class term per mapped datatype and one entry per profile region
/// of the finite catalogue.
pub(in crate::entailment) struct ValueCatalogue<T> {
    pub map: RdfMappedDatatypeSet,
    pub regions: Vec<RdfValueRegion>,
    pub classes: Vec<(RdfMappedDatatype, T)>,
    pub rdf_type: T,
}
impl<T: Clone + Eq> ValueCatalogue<T> {
    pub async fn resolve<S>(
        store: &mut S,
        map: RdfMappedDatatypeSet,
    ) -> Result<Self, ValueModelError<S::Error>>
    where
        S: ReasoningStore<Term = T>,
    {
        let rdf_type = store
            .resolve_iri(RDF_TYPE)
            .await
            .map_err(ValueModelError::Storage)?;
        let mut classes = Vec::with_capacity(map.len() as usize);
        for datatype in map.iter() {
            let term = store
                .resolve_iri(datatype.iri())
                .await
                .map_err(ValueModelError::Storage)?;
            classes.push((datatype, term));
        }
        Ok(Self {
            map,
            regions: map.regions(),
            classes,
            rdf_type,
        })
    }

    /// The mapped datatype this class term names, if any.
    pub fn datatype(&self, term: &T) -> Option<RdfMappedDatatype> {
        self.classes
            .iter()
            .find(|(_, class)| class == term)
            .map(|(datatype, _)| *datatype)
    }

    pub fn class(&self, datatype: RdfMappedDatatype) -> &T {
        &self
            .classes
            .iter()
            .find(|(candidate, _)| *candidate == datatype)
            .expect("only mapped datatypes are typed")
            .1
    }

    /// Indexes of the regions a resource typed by `typing` may denote a value of.
    pub fn within(&self, typing: RdfMappedDatatypeSet) -> impl Iterator<Item = usize> + '_ {
        self.regions
            .iter()
            .enumerate()
            .filter(move |(_, region)| region.lies_within(typing))
            .map(|(index, _)| index)
    }

    /// The datatypes containing every value a resource typed by `typing` may denote.
    pub fn entailed(&self, typing: RdfMappedDatatypeSet) -> RdfMappedDatatypeSet {
        self.within(typing)
            .map(|index| self.regions[index].profile())
            .reduce(RdfMappedDatatypeSet::intersection)
            .unwrap_or(typing)
    }

    /// The datatypes that some consistent subset of `typing` entails, and `typing`
    /// itself. For a consistent `typing` these are its entailed datatypes.
    pub fn supported(&self, typing: RdfMappedDatatypeSet) -> RdfMappedDatatypeSet {
        if self.within(typing).next().is_some() {
            return self.entailed(typing);
        }
        // A subset is consistent when it is within the profile of some region.
        self.regions
            .iter()
            .map(|region| region.profile().intersection(typing))
            .filter(|subset| !subset.is_empty())
            .flat_map(|subset| self.entailed(subset).iter())
            .chain(typing.iter())
            .collect()
    }

    /// Whether `typing` leaves a finite or a divided set of values.
    pub fn confines(&self, typing: RdfMappedDatatypeSet) -> bool {
        self.minimum(typing)
            .is_none_or(|region| self.is_finite(region))
    }

    /// The region whose profile is exactly the entailed profile, if one exists.
    pub fn minimum(&self, typing: RdfMappedDatatypeSet) -> Option<usize> {
        let entailed = self.entailed(typing);
        self.within(typing)
            .find(|index| self.regions[*index].profile() == entailed)
    }

    /// The region holding values with exactly this profile.
    pub fn region_of(&self, profile: RdfMappedDatatypeSet) -> Option<usize> {
        self.regions.iter().position(|r| r.profile() == profile)
    }

    pub fn is_finite(&self, region: usize) -> bool {
        self.regions[region].capacity() != RdfValueCapacity::Infinite
    }
}
