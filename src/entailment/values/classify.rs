use super::{TypedResources, ValueCatalogue, ValueModelError, ValueModelLimits, ValueTerms};
use crate::reasoning::{Evidence, Inference, Rdf12SourceDiagnostic, ReasoningStore, TripleSource};
use rdf_reasoning::{RdfMappedDatatype, RdfMappedDatatypeSet, RdfSelectedValue};

/// Whether isolated typed blanks need a value choice.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(in crate::entailment) enum Isolation {
    /// A blank occurring only in mapped typings is subsumed by any value of its
    /// regions; it needs no distinct value (RDF regime).
    ExemptBlanks,
    /// Every typed resource needs a value (RDFS ordinary-schema model).
    None,
}

/// A source closure with no D-model.
pub(in crate::entailment) enum ValueConflict<T> {
    /// The resource's datatypes share no value.
    EmptyIntersection {
        resource: T,
        typing: RdfMappedDatatypeSet,
    },
    /// A mapped datatype IRI, typed by `datatype`, denotes its datatype, which
    /// is no literal value.
    DatatypeValue {
        resource: T,
        datatype: RdfMappedDatatype,
    },
    /// The case analysis fixed the resource to a value of a region, and the
    /// closure types it by `datatype`, which holds no value of that region.
    OutsideRegion {
        resource: T,
        datatype: RdfMappedDatatype,
    },
}

impl<T> ValueConflict<T> {
    /// The source diagnostic of a conflict found without an enclosing case.
    pub fn into_diagnostic(self) -> Rdf12SourceDiagnostic<T> {
        match self {
            Self::EmptyIntersection { resource, typing } => {
                Rdf12SourceDiagnostic::EmptyValueIntersection {
                    member: resource,
                    datatypes: typing,
                }
            }
            Self::DatatypeValue { resource, datatype } => Rdf12SourceDiagnostic::DatatypeAsValue {
                member: resource,
                datatype,
            },
            Self::OutsideRegion { .. } => {
                unreachable!("only a value case fixes values to a region")
            }
        }
    }
}

/// A distinct unnamed value of one region, already chosen by an enclosing case.
#[derive(Clone)]
pub(in crate::entailment) struct FixedValue<T> {
    pub term: T,
    pub region: usize,
}

/// Use of one profile region by resources and named values.
#[derive(Default)]
pub(in crate::entailment) struct RegionUse {
    /// Resources needing a value whose typing admits this region.
    pub users: u64,
    /// Upper bound on named values in the region (literal occurrences).
    pub occurrences: u64,
    /// Distinct named values, retained only for tight finite regions.
    pub named: Vec<RdfSelectedValue>,
    /// Whether every user can take a distinct unnamed value.
    pub ample: bool,
}

/// A resource whose value must be chosen by case analysis.
pub(in crate::entailment) struct Constrained<T> {
    pub term: T,
    pub typing: RdfMappedDatatypeSet,
}

/// Completed classification counters and the bounded choice set.
pub(in crate::entailment) struct ValueResources<T> {
    /// bounded: one entry per catalogue region.
    pub regions: Vec<RegionUse>,
    /// bounded: `ValueModelLimits::resources`, together with `fixed`.
    pub constrained: Vec<Constrained<T>>,
    /// Values chosen by the enclosing case, in choice order.
    pub fixed: Vec<FixedValue<T>>,
    pub free: u64,
    pub isolated: u64,
    pub inferred: u64,
}

impl<T: PartialEq> ValueResources<T> {
    /// Resources of an enclosing case whose values are already chosen.
    pub fn with_fixed(fixed: Vec<FixedValue<T>>) -> Self {
        Self {
            fixed,
            ..Self::default()
        }
    }

    /// Regions a value of `typing` must be tried in. A new value of an ample
    /// region covers every region whose profile contains that region's profile.
    pub fn undominated(
        &self,
        catalogue: &ValueCatalogue<T>,
        typing: RdfMappedDatatypeSet,
    ) -> Vec<usize>
    where
        T: Clone + Eq,
    {
        // bounded: indexes of the finite catalogue's regions.
        let within: Vec<usize> = catalogue.within(typing).collect();
        let profile = |region: usize| catalogue.regions[region].profile();
        within
            .iter()
            .copied()
            .filter(|region| {
                !within.iter().any(|ample| {
                    ample != region
                        && self.regions[*ample].ample
                        && profile(*ample).is_subset_of(profile(*region))
                })
            })
            .collect()
    }

    fn fixed_region(&self, term: &T) -> Option<usize> {
        self.fixed
            .iter()
            .find(|value| value.term == *term)
            .map(|value| value.region)
    }
}

impl<T> Default for ValueResources<T> {
    fn default() -> Self {
        Self {
            regions: Vec::new(),
            constrained: Vec::new(),
            fixed: Vec::new(),
            free: 0,
            isolated: 0,
            inferred: 0,
        }
    }
}

/// Surveys and classifies typed resources of one consistent closure snapshot.
pub(in crate::entailment) struct ValueClassifier<'a, C: TripleSource, A> {
    pub closure: &'a C,
    pub catalogue: &'a ValueCatalogue<C::Term>,
    pub terms: &'a A,
    pub isolation: Isolation,
    pub limits: ValueModelLimits,
}
impl<C, A> ValueClassifier<'_, C, A>
where
    C: TripleSource,
    A: ValueTerms<Term = C::Term, Error = C::Error>,
{
    /// Count region users, detect conflicts and stage entailed datatype typings.
    ///
    /// A resource typed by `T` is in every datatype containing all values of
    /// the regions within `T`; those typings are entailed and staged.
    pub async fn survey<S>(
        &self,
        store: &mut S,
        resources: &mut ValueResources<C::Term>,
    ) -> Result<Option<ValueConflict<C::Term>>, ValueModelError<C::Error>>
    where
        S: ReasoningStore<Term = C::Term, Error = C::Error>,
    {
        resources.regions = self
            .catalogue
            .regions
            .iter()
            .map(|_| RegionUse::default())
            .collect();
        let mut typed = TypedResources::new(self.closure, self.catalogue, self.terms);
        while let Some(resource) = typed.next().await? {
            if self.catalogue.datatype(&resource.term).is_some() {
                let datatype = resource
                    .typing
                    .iter()
                    .next()
                    .expect("a typed resource has a mapped datatype");
                return Ok(Some(ValueConflict::DatatypeValue {
                    resource: resource.term,
                    datatype,
                }));
            }
            if !resource.typing.has_common_value() {
                return Ok(Some(ValueConflict::EmptyIntersection {
                    resource: resource.term,
                    typing: resource.typing,
                }));
            }
            if let Some(region) = resources.fixed_region(&resource.term) {
                let profile = self.catalogue.regions[region].profile();
                if let Some(datatype) = resource.typing.iter().find(|d| !profile.contains(*d)) {
                    return Ok(Some(ValueConflict::OutsideRegion {
                        resource: resource.term,
                        datatype,
                    }));
                }
                resources.regions[region].users += 1;
                continue;
            }
            if self.isolation == Isolation::ExemptBlanks
                && typed.is_isolated_blank(&resource.term).await?
            {
                resources.isolated += 1;
                continue;
            }
            for region in self.catalogue.within(resource.typing) {
                resources.regions[region].users += 1;
            }
            let entailed = self.catalogue.entailed(resource.typing);
            for datatype in entailed.iter() {
                if resource.typing.contains(datatype) {
                    continue;
                }
                if resources.inferred == self.limits.inferred() {
                    return Err(ValueModelError::InferredLimit);
                }
                let inference = Inference {
                    triple: [
                        resource.term.clone(),
                        self.catalogue.rdf_type.clone(),
                        self.catalogue.class(datatype).clone(),
                    ],
                    evidence: Evidence::ValueSpaceInclusion {
                        datatype,
                        typing: resource.typing,
                    },
                };
                if store
                    .insert_inferred(inference)
                    .await
                    .map_err(ValueModelError::Storage)?
                {
                    resources.inferred += 1;
                }
            }
        }
        Ok(None)
    }

    /// Mark ample regions, then split resources into free and constrained.
    ///
    /// A resource is free when the region of its entailed profile can give
    /// every possible user a distinct unnamed value. Call after named values
    /// are recorded in `resources.regions`.
    pub async fn classify(
        &self,
        resources: &mut ValueResources<C::Term>,
    ) -> Result<(), ValueModelError<C::Error>> {
        for (region, used) in self.catalogue.regions.iter().zip(&mut resources.regions) {
            let named = if used.named.is_empty() {
                used.occurrences
            } else {
                used.named.len() as u64
            };
            used.ample = region
                .capacity()
                .admits(u128::from(used.users) + u128::from(named));
        }
        let mut typed = TypedResources::new(self.closure, self.catalogue, self.terms);
        while let Some(resource) = typed.next().await? {
            if resources.fixed_region(&resource.term).is_some()
                || self.isolation == Isolation::ExemptBlanks
                    && typed.is_isolated_blank(&resource.term).await?
            {
                continue;
            }
            let free = self
                .catalogue
                .minimum(resource.typing)
                .is_some_and(|region| resources.regions[region].ample);
            if free {
                resources.free += 1;
                continue;
            }
            if resources.fixed.len() + resources.constrained.len()
                == self.limits.resources() as usize
            {
                return Err(ValueModelError::ResourceLimit);
            }
            resources.constrained.push(Constrained {
                term: resource.term,
                typing: resource.typing,
            });
        }
        Ok(())
    }
}
