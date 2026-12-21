use super::{
    Rdfs12ClosureConfig, Rdfs12ClosureError, Rdfs12ClosureOutcome, Rdfs12ClosureReport,
    resources::{MappedLiterals, Survey},
};
use crate::{
    entailment::{
        Rdf12SelectedMap,
        rdf::{MembershipTyper, SelectedReads, Unvalued},
        values::{Isolation, ValueCatalogue, ValueClassifier, ValueResources},
    },
    reasoning::{
        ContainerVocabulary, ExecutionProfile, LiteralRole, LiteralTermAccess, Rdf12AxiomSeeder,
        Rdf12ContainerAccess, Rdf12LiteralOccurrences, Rdf12LiteralPreflight, Rdf12LiteralTyper,
        Rdf12OccurrenceCursor, Rdf12OccurrenceTyper, Rdf12SourceDiagnosticSink, Rdf12WitnessStore,
        Rdfs12SourceError, Reasoner, ReasoningError, ReasoningStore, TripleSource,
    },
};
use rdf_reasoning::{
    Rdf12AxiomId, Rdf12ContainerProperty, Rdf12ExistentialAxiomId, RdfDatatypeIntersection,
    RdfMappedDatatypeSet,
};

/// Materializes the finite RDFS closure of one RDF 1.2 graph.
///
/// The closure holds everything the RDFS semantics entails about the names,
/// blanks and literals of the graph and the RDF and RDFS vocabulary, under the
/// mandatory datatype map and any selected datatypes:
///
/// - the RDF, RDFS and datatype axioms;
/// - the axioms of `rdf:_1` and of each container property in the graph. The
///   closure for every `rdf:_n` is infinite;
/// - one blank witness for each nonempty class the standard requires, and one
///   for each further combination of mapped datatypes with values of its own;
/// - literal typings, by the literal's value, and the typings of every appearing
///   term, terms inside triple terms included;
/// - everything the fourteen RDFS rules and value-space inclusion derive from
///   these. Tuples with a literal or triple term as subject are kept.
///
/// `rdfs14`, that each triple term is a proposition, is not materialized: it
/// would add tuples for each triple term. [`super::Rdfs12PropositionView`]
/// answers it from the stored closure.
///
/// The graph entails a target whose IRIs and literals all occur in the closure
/// exactly when the target matches the closure, under three conditions:
/// [`Rdfs12ClosureReport::confined`] is zero; equal literal values are
/// matched as equal; and no literal is used as a class or property. The standard
/// states the completeness of its closure as a conjecture, so this is an argument
/// and a tested property, not a theorem.
pub struct Rdfs12Closure {
    pub(super) config: Rdfs12ClosureConfig,
    pub(super) selected: Option<Rdf12SelectedMap>,
}
impl Rdfs12Closure {
    /// Close under the mandatory map: `xsd:string`, `rdf:langString` and
    /// `rdf:dirLangString`.
    pub const fn new(config: Rdfs12ClosureConfig) -> Self {
        Self {
            config,
            selected: None,
        }
    }

    /// Extend the datatype map. Of the map's value-model bounds only the
    /// inferred-typing cap applies, because the closure checks no value cases.
    #[must_use]
    pub fn with_selected(mut self, selected: Rdf12SelectedMap) -> Self {
        self.selected = (!selected.selection().is_empty()).then_some(selected);
        self
    }

    /// Inspect the source, then stage its closure in `store`.
    ///
    /// `store` must hold exactly the asserted RDF graph and nothing inferred.
    /// Every literal is read before the first write, so an ill-typed literal
    /// leaves the store unchanged. Each tuple goes to the store as soon as it is
    /// derived, and the next one is derived only when that write completes.
    /// No graph-sized relation is held in memory.
    ///
    /// # Errors
    /// Storage, metadata, cancellation or an exhausted budget abort the attempt;
    /// discard the store.
    pub async fn run<S, A, D>(
        &self,
        store: &mut S,
        access: &A,
        sink: &mut D,
    ) -> Result<Rdfs12ClosureOutcome, Rdfs12ClosureError<S::Term, S::Error>>
    where
        S: Rdf12WitnessStore,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>
            + Rdf12ContainerAccess<Term = S::Term, Error = S::Error>,
        D: Rdf12SourceDiagnosticSink<Term = S::Term, Error = S::Error>,
    {
        let config = self.config;
        let mut report = Rdfs12ClosureReport::default();
        let mut reads = self.selected.map(SelectedReads::new);
        let source = store.snapshot().await.map_err(ReasoningError::Storage)?;
        let inspected =
            Rdf12LiteralPreflight::new(config.traversal, config.inspection, LiteralRole::Source)
                .run(&source, access, sink)
                .await?;
        report.literals = inspected.literals;
        report.lexical_bytes = inspected.lexical_bytes;
        let mut ill_typed = inspected.diagnostics != 0;
        if let Some(reads) = reads.as_mut() {
            ill_typed |= reads
                .inspect_source(&source, access, sink, config.traversal, config.inspection)
                .await?;
        }
        if !ill_typed {
            self.seed(store, access, &mut report).await?;
            self.type_terms(
                store,
                &source,
                access,
                reads.as_mut(),
                Unvalued::Refuse,
                &mut report,
            )
            .await?;
        }
        if let Some(reads) = &reads {
            report.add(|r| &mut r.lexical_bytes, reads.report.lexical_bytes)?;
        }
        if ill_typed
            || !self
                .close(store, &source, access, sink, &mut report)
                .await?
        {
            return Ok(Rdfs12ClosureOutcome::Inconsistent(report));
        }
        Ok(Rdfs12ClosureOutcome::Closed(report))
    }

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

    pub(super) async fn seed<S, A>(
        &self,
        store: &mut S,
        access: &A,
        report: &mut Rdfs12ClosureReport,
    ) -> Result<(), Rdfs12ClosureError<S::Term, S::Error>>
    where
        S: Rdf12WitnessStore,
        A: Rdf12ContainerAccess<Term = S::Term, Error = S::Error>,
    {
        let mut seeds = Rdf12AxiomSeeder::new(self.config.axioms);
        // Rules only rearrange terms: every container property of the closure
        // already appears in the source.
        ContainerVocabulary {
            traversal: self.config.traversal,
            iri_bytes: self.config.iri_bytes,
        }
        .run(store, access, &mut seeds)
        .await?;
        for &family in Rdf12AxiomId::ALL {
            seeds.seed_family(store, family).await?;
        }
        for datatype in self.selected.iter().flat_map(|map| map.selection().rules()) {
            seeds.seed_selected(store, datatype).await?;
        }
        let first =
            Rdf12ContainerProperty::try_new("http://www.w3.org/1999/02/22-rdf-syntax-ns#_1")
                .expect("canonical standard container IRI");
        seeds.seed_container(store, &first).await?;
        for id in self.witnesses() {
            seeds.seed_existential(store, id).await?;
        }
        report.seeded = seeds.inferred();
        report.inferred = seeds.inferred();
        Ok(())
    }

    // GrdfD1 with the datatype iff-condition, rdfD2 and rdfs4. No rule creates a
    // literal or a triple term, so one pass before the rules is enough.
    pub(super) async fn type_terms<S, G, A>(
        &self,
        store: &mut S,
        source: &G,
        access: &A,
        reads: Option<&mut SelectedReads>,
        unvalued: Unvalued,
        report: &mut Rdfs12ClosureReport,
    ) -> Result<(), Rdfs12ClosureError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        G: TripleSource<Term = S::Term, Error = S::Error>,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
    {
        let config = self.config;
        let roots = source
            .scan([None, None, None])
            .await
            .map_err(ReasoningError::Storage)?;
        let mut literals =
            Rdf12LiteralOccurrences::new(roots, access, LiteralRole::Source, config.traversal);
        let typed = Rdf12LiteralTyper::new(config.literals, LiteralRole::Source)
            .skip_ill_typed(unvalued == Unvalued::Skip)
            .run(store, &mut literals)
            .await
            .map_err(Rdfs12SourceError::Literals)?;
        report.add(|r| &mut r.inferred, typed.inferred)?;
        report.add(|r| &mut r.lexical_bytes, typed.bytes)?;
        if let Some(reads) = reads {
            let typed = MembershipTyper {
                reads,
                traversal: config.traversal,
                occurrences: config.literals.occurrences(),
                inferred: config.literals.inferred(),
                unvalued,
            }
            .run(store, source, access)
            .await?;
            report.add(|r| &mut r.inferred, typed)?;
        }
        // The union includes the axioms, whose terms appear in the closure too.
        let roots = store
            .snapshot()
            .await
            .map_err(ReasoningError::Storage)?
            .scan([None, None, None])
            .await
            .map_err(ReasoningError::Storage)?;
        let mut terms =
            Rdf12OccurrenceCursor::new(roots, access, LiteralRole::Source, config.traversal);
        let typed = Rdf12OccurrenceTyper::new(config.structural.inferred(), LiteralRole::Source)
            .run(store, &mut terms)
            .await
            .map_err(Rdfs12SourceError::Occurrences)?;
        report.add(|r| &mut r.inferred, typed.inferred)
    }

    /// Run the rules and value-space inclusion to their common fixpoint, then
    /// check the datatype conditions. Returns whether none is violated.
    async fn close<S, A, D>(
        &self,
        store: &mut S,
        source: &S::Snapshot,
        access: &A,
        sink: &mut D,
        report: &mut Rdfs12ClosureReport,
    ) -> Result<bool, Rdfs12ClosureError<S::Term, S::Error>>
    where
        S: Rdf12WitnessStore,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
        D: Rdf12SourceDiagnosticSink<Term = S::Term, Error = S::Error>,
    {
        let (map, limits) = Rdf12SelectedMap::value_map(self.selected);
        let catalogue = ValueCatalogue::resolve(store, map).await?;
        // Every datatype typing of a literal so far follows from its value.
        let typed = store.snapshot().await.map_err(ReasoningError::Storage)?;
        let terms = MappedLiterals { access, map };
        let mut closed = None;
        let closure = loop {
            let run = Reasoner::new(ExecutionProfile::RdfsCore, self.config.structural)
                .extend(store, closed.as_ref())
                .await?;
            report.add(|r| &mut r.inferred, run.inferred)?;
            report.add(|r| &mut r.structural.inferred, run.inferred)?;
            report.add(|r| &mut r.structural.matches, run.matches)?;
            report.structural.rounds = report.structural.rounds.saturating_add(run.rounds);
            let closure = store.snapshot().await.map_err(ReasoningError::Storage)?;
            let mut resources = ValueResources::default();
            let conflict = ValueClassifier {
                closure: &closure,
                catalogue: &catalogue,
                terms: &terms,
                isolation: Isolation::None,
                limits,
            }
            .survey(store, &mut resources)
            .await?;
            if let Some(conflict) = conflict {
                sink.record(conflict.into_diagnostic())
                    .await
                    .map_err(ReasoningError::Storage)?;
                return Ok(false);
            }
            if resources.inferred == 0 {
                break closure;
            }
            report.add(|r| &mut r.inferred, resources.inferred)?;
            closed = Some(closure);
        };
        let survey = Survey {
            source,
            typed: &typed,
            closure: &closure,
            catalogue: &catalogue,
            terms: &terms,
        };
        let violation = match survey.false_literal_typing().await? {
            None => survey.false_inclusion(store).await?,
            violation => violation,
        };
        if let Some(diagnostic) = violation {
            sink.record(diagnostic)
                .await
                .map_err(ReasoningError::Storage)?;
            return Ok(false);
        }
        // bounded: one term per witness of the finite catalogue.
        let mut witnesses = Vec::new();
        for id in self.witnesses() {
            let witness = store
                .resolve_existential_blank(id)
                .await
                .map_err(ReasoningError::Storage)?;
            if id == Rdf12ExistentialAxiomId::Rdfs14a {
                report.propositions = survey.proposition_typings(store, &witness).await?;
            } else {
                witnesses.push(witness);
            }
        }
        report.confined = survey.confined(&witnesses).await?;
        Ok(true)
    }
}
impl Rdfs12ClosureReport {
    pub(super) fn add<T, E>(
        &mut self,
        counter: impl FnOnce(&mut Self) -> &mut u64,
        count: u64,
    ) -> Result<(), Rdfs12ClosureError<T, E>> {
        let counter = counter(self);
        *counter = counter
            .checked_add(count)
            .ok_or(Rdfs12ClosureError::CounterOverflow)?;
        Ok(())
    }
}
