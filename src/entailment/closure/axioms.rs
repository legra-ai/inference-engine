//! The axioms of a closure.
use super::{Rdfs12Closure, Rdfs12ClosureError, Rdfs12ClosureReport, constants::ProgramTerms};
use crate::{
    entailment::Rdf12SelectedMap,
    reasoning::{
        ContainerVocabulary, Rdf12AxiomSeeder, Rdf12ContainerAccess, Rdf12WitnessStore,
        ReasoningError,
    },
};
use rdf_reasoning::{
    Rdf12AxiomId, Rdf12ContainerProperty, Rdf12ExistentialAxiomId, RdfDatatypeIntersection,
    RdfMappedDatatypeSet,
};

impl Rdfs12Closure {
    /// The nonempty classes that need a blank witness.
    // bounded: four standard requirements, one per selected datatype and at most one
    // per profile region of the finite catalogue.
    pub(super) fn witnesses(&self) -> Vec<Rdf12ExistentialAxiomId> {
        let mut witnesses = Rdf12ExistentialAxiomId::ALL.to_vec();
        if let Some(map) = self.selected {
            let selection = map.selection();
            witnesses.extend(
                selection
                    .rules()
                    .map(Rdf12ExistentialAxiomId::SelectedRdfD1a),
            );
            let map = selection.mapped();
            let regions = map.regions();
            let profiles = regions.iter().map(|region| region.profile());
            // Value-space inclusion gives the witness of one datatype these typings.
            let of_one_datatype = |profile: RdfMappedDatatypeSet| {
                map.iter().any(|datatype| {
                    profiles
                        .clone()
                        .filter(|other| other.contains(datatype))
                        .reduce(RdfMappedDatatypeSet::intersection)
                        == Some(profile)
                })
            };
            for profile in profiles.clone().filter(|p| !of_one_datatype(*p)) {
                witnesses.push(Rdf12ExistentialAxiomId::SelectedIntersection(
                    RdfDatatypeIntersection::try_new(profile)
                        .expect("a region's values are common to its profile"),
                ));
            }
        }
        witnesses
    }

    /// Stage the axioms of the graph. Returns the closed axioms that the store
    /// already had, if it had them.
    pub(super) async fn seed<S, A>(
        &self,
        store: &mut S,
        named: &ProgramTerms<S::Term, S::Error>,
        access: &A,
        report: &mut Rdfs12ClosureReport,
    ) -> Result<Option<S::Snapshot>, Rdfs12ClosureError<S::Term, S::Error>>
    where
        S: Rdf12WitnessStore,
        A: Rdf12ContainerAccess<Term = S::Term, Error = S::Error>,
    {
        let mut seeds = Rdf12AxiomSeeder::new(self.config.axioms);
        // Rules only rearrange terms: every container property of the closure
        // already appears in the source, or a rule of the caller names it.
        let vocabulary = ContainerVocabulary {
            traversal: self.config.traversal,
            iri_bytes: self.config.iri_bytes,
        };
        vocabulary.run(store, access, &mut seeds).await?;
        vocabulary.of(store, named, access, &mut seeds).await?;
        let closed = store.closed_axioms().await;
        let closed = closed.map_err(ReasoningError::Storage)?;
        if closed.is_none() {
            self.seed_fixed(store, &mut seeds).await?;
        }
        report.seeded = seeds.inferred();
        report.add(|r| &mut r.inferred, seeds.inferred())?;
        // The axioms are closed under the named rules, but not under a program.
        Ok(closed.filter(|_| self.program.is_none()))
    }

    /// Stage the axioms that every graph has under this datatype map.
    async fn seed_fixed<S: Rdf12WitnessStore>(
        &self,
        store: &mut S,
        seeds: &mut Rdf12AxiomSeeder,
    ) -> Result<(), ReasoningError<S::Error>> {
        for &family in Rdf12AxiomId::ALL {
            seeds.seed_family(store, family).await?;
        }
        for datatype in self.selected.iter().flat_map(|map| map.selection().rules()) {
            seeds.seed_selected(store, datatype).await?;
        }
        let (map, _) = Rdf12SelectedMap::value_map(self.selected);
        for family in self.rules.axioms() {
            seeds.seed_owl(store, family, map).await?;
        }
        let first =
            Rdf12ContainerProperty::try_new("http://www.w3.org/1999/02/22-rdf-syntax-ns#_1")
                .expect("canonical standard container IRI");
        seeds.seed_container(store, &first).await?;
        for id in self.witnesses() {
            seeds.seed_existential(store, id).await?;
        }
        Ok(())
    }
}
