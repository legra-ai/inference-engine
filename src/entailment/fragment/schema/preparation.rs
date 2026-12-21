use super::{
    super::{
        Rdfs12FragmentError, Rdfs12SchemaOutcome, Rdfs12ValueReport,
        admission::{Admission, SourceGrammar},
        schema_store::CancelledStore,
    },
    Attempt, Rdfs12SchemaEntailment,
    closure::ValueClosure,
    target_typing::TargetTypings,
};
use crate::{
    entailment::{
        EntailmentReport, IriTermAccess, ValueModelLimits,
        matcher::State,
        values::{LiteralFree, ValueCatalogue, ValueResources},
    },
    reasoning::{
        LiteralRole, LiteralRuleSelection, Rdf12AxiomSeeder, ReasoningStore, RunReport,
        TripleSource,
    },
};
use rdf_reasoning::Rdf12AxiomId;

/// Both admitted inputs with the closed source, or an early outcome.
pub(super) enum Prepared<S: ReasoningStore> {
    Decided(Rdfs12SchemaOutcome<S::Term>),
    Closed(Box<ClosedSource<S>>),
}

/// The closed source of one attempt, with its typed resources classified.
pub(super) struct ClosedSource<S: ReasoningStore> {
    pub attempt: Attempt<S::Term>,
    pub catalogue: ValueCatalogue<S::Term>,
    pub closure: S::Snapshot,
    pub resources: ValueResources<S::Term>,
}

impl Rdfs12SchemaEntailment {
    /// Admit both inputs, check the fresh scratch and close the source.
    pub(super) async fn prepare<S, D, E, A>(
        &self,
        source: &S,
        scratch: &mut D,
        target: &E,
        access: &A,
        selection: LiteralRuleSelection,
        limits: ValueModelLimits,
    ) -> Result<Prepared<D>, Rdfs12FragmentError<S::Term, S::Error>>
    where
        S: TripleSource,
        D: ReasoningStore<Term = S::Term, Error = S::Error>,
        E: TripleSource<Term = S::Term, Error = S::Error>,
        A: IriTermAccess<Term = S::Term, Error = S::Error>,
    {
        Self::cancelled(scratch, access)?;
        let source_occurrences = match self
            .fragment
            .admit_grammar(
                source,
                access,
                LiteralRole::Source,
                SourceGrammar::DatatypeSchema(selection),
            )
            .await?
        {
            Admission::Accepted { count, .. } => count,
            Admission::Unsupported {
                restriction,
                occurrence,
            } => {
                return Ok(Prepared::Decided(Rdfs12SchemaOutcome::Unsupported {
                    restriction,
                    occurrence,
                }));
            }
        };
        Self::cancelled(scratch, access)?;
        let (target_occurrences, standard_constraint, datatype_typing) = match self
            .fragment
            .admit(target, access, LiteralRole::TargetContext)
            .await?
        {
            Admission::Accepted {
                count,
                standard_constraint,
                datatype_typing,
                ..
            } => (count, standard_constraint, datatype_typing),
            Admission::Unsupported {
                restriction,
                occurrence,
            } => {
                return Ok(Prepared::Decided(Rdfs12SchemaOutcome::Unsupported {
                    restriction,
                    occurrence,
                }));
            }
        };
        Self::cancelled(scratch, access)?;
        let initial = scratch
            .snapshot()
            .await
            .map_err(|error| Rdfs12FragmentError::Graph {
                role: LiteralRole::Source,
                error,
            })?;
        Self::cancelled(scratch, access)?;
        let mut work = State {
            limits: self.fragment.limits.search,
            steps: 0,
        };
        Self::inclusion(source, &initial, access, &mut work, scratch).await?;
        Self::inclusion(&initial, source, access, &mut work, scratch).await?;
        drop(initial);
        Self::cancelled(scratch, access)?;
        let initial_state_steps = work.steps;
        let typings = if datatype_typing.is_some() {
            TargetTypings::read(&self.fragment, selection, target, access, &mut work).await?
        } else {
            TargetTypings::none(selection)
        };
        let mut store = CancelledStore {
            store: scratch,
            access,
        };
        if typings.literal_class {
            self.declare_datatypes(&mut store, selection).await?;
        }
        let catalogue = ValueCatalogue::resolve(&mut store, selection.mapped()).await?;
        let mut structural = RunReport::default();
        let closed = self
            .close_values(
                &mut store,
                &LiteralFree(access),
                &catalogue,
                &[],
                limits,
                &mut structural,
            )
            .await?;
        let (closure, resources) = match closed {
            ValueClosure::Closed {
                snapshot,
                resources,
            } => (snapshot, resources),
            ValueClosure::Contradiction(occurrence) => {
                return Ok(Prepared::Decided(Rdfs12SchemaOutcome::Inconsistent {
                    occurrence,
                }));
            }
        };
        Self::cancelled(scratch, access)?;
        let attempt = Attempt {
            source_occurrences,
            target_occurrences,
            initial_state_steps,
            standard_constraint,
            typings,
            structural,
            values: Rdfs12ValueReport {
                inferred: resources.inferred,
                free: resources.free,
                constrained: resources.constrained.len() as u64,
                cases: 0,
            },
            matching: EntailmentReport {
                entailed: false,
                target_triples: 0,
                steps: work.steps,
            },
            work,
        };
        Ok(Prepared::Closed(Box::new(ClosedSource {
            attempt,
            catalogue,
            closure,
            resources,
        })))
    }

    // Every mapped datatype is a subclass of `rdfs:Literal` (`rdfs1`, `rdfs13`).
    async fn declare_datatypes<D: ReasoningStore>(
        &self,
        store: &mut D,
        selection: LiteralRuleSelection,
    ) -> Result<(), Rdfs12FragmentError<D::Term, D::Error>> {
        let mut seeds = Rdf12AxiomSeeder::new(self.structural.inferred());
        seeds
            .seed_family(store, Rdf12AxiomId::DefaultDatatypes)
            .await
            .map_err(Rdfs12FragmentError::Core)?;
        for datatype in selection.rules() {
            seeds
                .seed_selected(store, datatype)
                .await
                .map_err(Rdfs12FragmentError::Core)?;
        }
        Ok(())
    }
}
