use super::Rdfs12SchemaEntailment;
use crate::{
    entailment::{
        ValueModelLimits,
        fragment::Rdfs12FragmentError,
        values::{
            FixedValue, Isolation, ValueCatalogue, ValueClassifier, ValueConflict, ValueResources,
            ValueTerms,
        },
    },
    reasoning::{
        ExecutionProfile, LiteralRole, OccurrencePath, Reasoner, ReasoningStore, RunReport,
        TermOccurrence, TermPosition,
    },
};
use rdf_reasoning::RdfMappedDatatype;

/// The structural and value closure of one case.
pub(super) enum ValueClosure<S: ReasoningStore> {
    /// Closed, with every typed resource classified.
    Closed {
        snapshot: S::Snapshot,
        resources: ValueResources<S::Term>,
    },
    /// This typing has no value: the case has no model.
    Contradiction(TermOccurrence<S::Term>),
}

impl Rdfs12SchemaEntailment {
    /// Close `store` under the structural rules and entailed datatype typings.
    ///
    /// Each resource typed by a mapped datatype denotes a literal value; its
    /// entailed typings are staged and the rules run again until neither adds a
    /// tuple. A resource typed only by `rdfs:Literal` denotes itself: literal
    /// values need not belong to a mapped datatype.
    pub(super) async fn close_values<S, A>(
        &self,
        store: &mut S,
        terms: &A,
        catalogue: &ValueCatalogue<S::Term>,
        fixed: &[FixedValue<S::Term>],
        limits: ValueModelLimits,
        structural: &mut RunReport,
    ) -> Result<ValueClosure<S>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        A: ValueTerms<Term = S::Term, Error = S::Error>,
    {
        let mut inferred = 0_u64;
        let reasoner = Reasoner::new(ExecutionProfile::RdfsCore, self.structural);
        loop {
            let run = reasoner
                .run(store)
                .await
                .map_err(Rdfs12FragmentError::Core)?;
            structural.rounds = structural.rounds.saturating_add(run.rounds);
            structural.matches = structural.matches.saturating_add(run.matches);
            structural.inferred = structural.inferred.saturating_add(run.inferred);
            Self::check(store, terms)?;
            let snapshot = store
                .snapshot()
                .await
                .map_err(|error| Rdfs12FragmentError::Graph {
                    role: LiteralRole::Source,
                    error,
                })?;
            Self::check(store, terms)?;
            let classifier = ValueClassifier {
                closure: &snapshot,
                catalogue,
                terms,
                isolation: Isolation::None,
                limits,
            };
            let mut resources = ValueResources::with_fixed(fixed.to_vec());
            if let Some(conflict) = classifier.survey(store, &mut resources).await? {
                let (resource, datatype) = match conflict {
                    ValueConflict::EmptyIntersection { resource, typing } => (
                        resource,
                        typing
                            .iter()
                            .next()
                            .expect("conflicting typings are nonempty"),
                    ),
                    ValueConflict::DatatypeValue { resource, datatype }
                    | ValueConflict::OutsideRegion { resource, datatype } => (resource, datatype),
                };
                return Ok(ValueClosure::Contradiction(Self::typing(
                    catalogue, resource, datatype,
                )));
            }
            Self::check(store, terms)?;
            inferred = inferred.saturating_add(resources.inferred);
            // Entailed datatype typings can reach superclasses; close again.
            if resources.inferred == 0 {
                classifier.classify(&mut resources).await?;
                resources.inferred = inferred;
                return Ok(ValueClosure::Closed {
                    snapshot,
                    resources,
                });
            }
        }
    }

    fn check<S, A>(store: &S, terms: &A) -> Result<(), Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        A: ValueTerms<Term = S::Term, Error = S::Error>,
    {
        if store.is_cancelled() || terms.is_cancelled() {
            Err(Rdfs12FragmentError::Cancelled)
        } else {
            Ok(())
        }
    }

    /// The closure typing triple of `term` into `datatype`.
    pub(super) fn typing<T: Clone + Eq>(
        catalogue: &ValueCatalogue<T>,
        term: T,
        datatype: RdfMappedDatatype,
    ) -> TermOccurrence<T> {
        let root = [
            term.clone(),
            catalogue.rdf_type.clone(),
            catalogue.class(datatype).clone(),
        ];
        TermOccurrence {
            term,
            root: root.clone(),
            parent: root,
            role: LiteralRole::Source,
            path: OccurrencePath::root(TermPosition::Subject),
        }
    }
}
