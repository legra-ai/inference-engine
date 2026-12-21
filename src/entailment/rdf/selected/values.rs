use super::{NamedValues, SelectedReads};
use crate::{
    entailment::{
        EntailmentReport, EntailmentTerms, IriTermAccess, SimpleEntailment, ValueModelError,
        ValueModelLimits,
        numeric::{access, compare::Comparison, values::LexicalBudget},
        rdf::{Rdf12Entailment, Rdf12EntailmentError},
        values::{
            Assignments, Denotation, Isolation, ModelEquality, ModelGraph, ValueCatalogue,
            ValueClassifier, ValueConflict, ValueResources, ValueTerms,
        },
    },
    reasoning::{
        LiteralTermAccess, Rdf12SourceDiagnostic, Rdf12SourceDiagnosticSink, ReasoningError,
        ReasoningStore, TripleSource,
    },
};
use rdf_reasoning::RdfMappedDatatypeSet;
use std::num::{NonZeroU32, NonZeroU64};

// Under the mandatory map every region is infinite: no resource is constrained
// and no typing beyond its own datatype is entailed, so these bounds never bind.
const DEFAULT_MAP_LIMITS: ValueModelLimits = ValueModelLimits::new(
    NonZeroU32::MIN,
    NonZeroU32::MIN,
    NonZeroU64::MIN,
    NonZeroU64::MIN,
);

/// The datatype map and typed resources of one consistent RDF closure.
pub(in crate::entailment::rdf) struct ValueSurvey<T> {
    pub catalogue: ValueCatalogue<T>,
    pub resources: ValueResources<T>,
}

/// The completed value-model decision.
pub(in crate::entailment::rdf) struct ModelDecision {
    pub matching: EntailmentReport,
}

/// Literal detection through the RDF regime's literal access.
pub(in crate::entailment::rdf) struct RdfTerms<'a, A>(pub &'a A);
impl<A: EntailmentTerms> EntailmentTerms for RdfTerms<'_, A> {
    type Term = A::Term;
    type Error = A::Error;
    async fn is_blank(&self, term: &A::Term) -> Result<bool, A::Error> {
        self.0.is_blank(term).await
    }
    async fn triple_term(&self, term: &A::Term) -> Result<Option<[A::Term; 3]>, A::Error> {
        self.0.triple_term(term).await
    }
    fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }
}
impl<A: LiteralTermAccess> ValueTerms for RdfTerms<'_, A> {
    async fn is_literal(&self, term: &A::Term) -> Result<bool, A::Error> {
        Ok(self.0.open_literal(term).await?.is_some())
    }
}

impl Rdf12Entailment {
    /// Find datatype IRIs and empty intersections among typed resources, and
    /// stage every entailed datatype typing. Diagnostics go to `sink`; returns
    /// `None` when the source is inconsistent.
    pub(in crate::entailment::rdf) async fn survey_values<S, A, D>(
        &self,
        store: &mut S,
        access: &A,
        sink: &mut D,
    ) -> Result<Option<ValueSurvey<S::Term>>, Rdf12EntailmentError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
        D: Rdf12SourceDiagnosticSink<Term = S::Term, Error = S::Error>,
    {
        let (map, limits) = self.value_map();
        let catalogue = ValueCatalogue::resolve(store, map).await?;
        let closure = store.snapshot().await.map_err(Self::storage)?;
        let terms = RdfTerms(access);
        let mut resources = ValueResources::default();
        let conflict = ValueClassifier {
            closure: &closure,
            catalogue: &catalogue,
            terms: &terms,
            isolation: Isolation::ExemptBlanks,
            limits,
        }
        .survey(store, &mut resources)
        .await?;
        let Some(conflict) = conflict else {
            return Ok(Some(ValueSurvey {
                catalogue,
                resources,
            }));
        };
        let diagnostic = match conflict {
            ValueConflict::EmptyIntersection { resource, typing } => {
                Rdf12SourceDiagnostic::EmptyValueIntersection {
                    member: resource,
                    datatypes: typing,
                }
            }
            ValueConflict::DatatypeValue { resource, datatype } => {
                Rdf12SourceDiagnostic::DatatypeAsValue {
                    member: resource,
                    datatype,
                }
            }
            ValueConflict::OutsideRegion { .. } => {
                unreachable!("the RDF regime surveys no fixed values")
            }
        };
        sink.record(diagnostic).await.map_err(Self::storage)?;
        Ok(None)
    }

    /// Record named values, choose free and constrained resources, then check
    /// the target in every undominated value model of the source closure.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::entailment::rdf) async fn decide_models<S, C, G, A>(
        &self,
        reads: &mut SelectedReads,
        survey: &mut ValueSurvey<S::Term>,
        source: &S,
        closure: &C,
        target: &G,
        access: &A,
    ) -> Result<Option<ModelDecision>, Rdf12EntailmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        C: TripleSource<Term = S::Term, Error = S::Error>,
        G: TripleSource<Term = S::Term, Error = S::Error>,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>
            + IriTermAccess<Term = S::Term, Error = S::Error>,
    {
        let config = self.config;
        let map = reads.map();
        NamedValues {
            reads,
            traversal: config.traversal,
            occurrences: config.literals.occurrences(),
        }
        .record(
            source,
            target,
            access,
            &survey.catalogue,
            &mut survey.resources.regions,
        )
        .await?;
        let terms = RdfTerms(access);
        ValueClassifier {
            closure,
            catalogue: &survey.catalogue,
            terms: &terms,
            isolation: Isolation::ExemptBlanks,
            limits: map.models,
        }
        .classify(&mut survey.resources)
        .await?;
        let resources = &survey.resources;
        reads.report.free = resources.free;
        reads.report.isolated = resources.isolated;
        reads.report.constrained = resources.constrained.len() as u64;
        let mut assignments = Assignments::new(&survey.catalogue, resources);
        let mut decision = None;
        while assignments.advance() {
            if reads.report.models == map.models.models() {
                return Err(ValueModelError::ModelLimit.into());
            }
            reads.report.models += 1;
            // bounded: one entry per constrained resource.
            let assignment: Vec<(S::Term, Denotation)> = assignments
                .current()
                .map(|(term, denotation)| (term.clone(), denotation.clone()))
                .collect();
            let typings = Self::typings(&survey.catalogue, &assignment);
            let graph = ModelGraph {
                closure,
                typings: &typings,
            };
            let mut comparison = Comparison::new(
                access,
                map.selection(),
                LexicalBudget::new(map.values),
                config.search,
            );
            let matching = SimpleEntailment::new(config.search)
                .check_equivalent(
                    &access::Graph(&graph),
                    &access::Graph(target),
                    &access::Access(access),
                    &mut ModelEquality {
                        comparison: &mut comparison,
                        assignment: &assignment,
                    },
                )
                .await
                .map_err(ValueModelError::Search)?;
            reads.report.lexical_bytes += comparison.lexical_bytes();
            decision = Some(ModelDecision { matching });
            if !matching.entailed {
                break;
            }
        }
        Ok(decision)
    }

    // The typings of each assigned value; bounded by the assignment.
    fn typings<T: Clone + Eq>(
        catalogue: &ValueCatalogue<T>,
        assignment: &[(T, Denotation)],
    ) -> Vec<[T; 3]> {
        assignment
            .iter()
            .flat_map(|(term, denotation)| {
                denotation.profile(catalogue).iter().map(move |datatype| {
                    [
                        term.clone(),
                        catalogue.rdf_type.clone(),
                        catalogue.class(datatype).clone(),
                    ]
                })
            })
            .collect()
    }

    fn value_map(&self) -> (RdfMappedDatatypeSet, ValueModelLimits) {
        match self.selected {
            Some(map) => (map.selection().mapped(), map.models),
            None => (RdfMappedDatatypeSet::with_defaults([]), DEFAULT_MAP_LIMITS),
        }
    }
}

impl<T, E> From<ValueModelError<E>> for Rdf12EntailmentError<T, E> {
    fn from(error: ValueModelError<E>) -> Self {
        match error {
            ValueModelError::Cancelled => Self::Preparation(ReasoningError::Cancelled.into()),
            error => Self::ValueModels(error),
        }
    }
}
