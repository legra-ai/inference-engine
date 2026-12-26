use super::{
    Rdfs12Finding, Rdfs12FindingSink, Rdfs12TolerantReport,
    facts::DatatypeFacts,
    guard::{Guard, Reported},
    literals::Unvalued as UnvaluedLiterals,
    view::SoundView,
};
use crate::{
    entailment::{
        Rdf12SelectedMap, Rdfs12Closure, Rdfs12ClosureError, ValueModelError,
        closure::{
            constants::ProgramTerms,
            resources::{MappedLiterals, RDFS, Survey},
        },
        rdf::{SelectedReads, Unvalued},
        values::{TypedResources, ValueCatalogue, ValueTerms},
    },
    reasoning::{
        Evidence, Inference, LiteralRole, LiteralTermAccess, Rdf12ContainerAccess,
        Rdf12LiteralPreflight, Rdf12WitnessStore, ReasoningError, ReasoningStore, TripleSource,
    },
};
use rdf_reasoning::{Rdf12ExistentialAxiomId, RdfMappedDatatypeSet};
use std::sync::Arc;

type ClosureError<S> =
    Rdfs12ClosureError<<S as ReasoningStore>::Term, <S as ReasoningStore>::Error>;

/// What is known of a graph before the rules run.
struct Given<V> {
    /// The asserted rows.
    source: V,
    /// Closed axioms that the store started with.
    axioms: Option<V>,
    /// Datatypes of the literals without a known value.
    unvalued: RdfMappedDatatypeSet,
}

impl Rdfs12Closure {
    /// Stage a closure of `store` even if the graph is inconsistent under the
    /// datatype map, and report every conflict to `sink`.
    ///
    /// Everything follows from an inconsistent graph, so its RDFS closure is of no
    /// use. This closure is a repair, not an entailment decision: use
    /// [`Self::run`] to decide consistency. For a graph without findings both give
    /// the same closure. Otherwise:
    ///
    /// - A literal without a known value ([`Rdfs12Finding::IllTypedLiteral`],
    ///   [`Rdfs12Finding::UncheckedLiteral`]) is an unknown resource. It is not
    ///   typed by its datatype nor by any other mapped datatype. The rules still
    ///   use the triples that contain it.
    /// - A tuple that is false under the map alone is not derived, and has no
    ///   consequences when it is asserted: a literal typed by a datatype that lacks
    ///   its value ([`Rdfs12Finding::LiteralOutsideDatatype`]), a mapped datatype
    ///   typed by one ([`Rdfs12Finding::DatatypeAsValue`]), and a mapped datatype as
    ///   a subclass of one that lacks some of its values
    ///   ([`Rdfs12Finding::FalseDatatypeInclusion`]).
    /// - A resource in datatypes without a common value
    ///   ([`Rdfs12Finding::EmptyValueIntersection`]) keeps those typings and what the
    ///   rules derive from each. Of the datatypes that contain its possible values
    ///   it gets those that some consistent subset of its typings entails.
    /// - Facts that match an inconsistency rule ([`Rdfs12Finding::OwlViolation`]), if the
    ///   closure has [`RuleBlock::OwlConsistency`](crate::reasoning::RuleBlock::OwlConsistency), stay with all that follows from them.
    ///
    /// No order of rules or rows changes the result. `store` has the same contract
    /// as for [`Self::run`].
    ///
    /// # Errors
    /// Storage, metadata, cancellation or an exhausted budget abort the attempt;
    /// discard the store. Findings are never an error.
    pub async fn run_tolerant<S, A, D>(
        &self,
        store: &mut S,
        access: &A,
        sink: &mut D,
    ) -> Result<Rdfs12TolerantReport, ClosureError<S>>
    where
        S: Rdf12WitnessStore,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>
            + Rdf12ContainerAccess<Term = S::Term, Error = S::Error>,
        D: Rdfs12FindingSink<Term = S::Term, Error = S::Error>,
    {
        let config = self.config;
        let mut report = Rdfs12TolerantReport::default();
        self.state_facts(store, &mut report.closure).await?;
        let named = ProgramTerms::of(store, self.whole()).await?;
        let source = store.snapshot().await.map_err(ReasoningError::Storage)?;
        let mut unvalued = UnvaluedLiterals::new(sink);
        let preflight =
            Rdf12LiteralPreflight::new(config.traversal, config.inspection, LiteralRole::Source);
        let inspected = preflight.run(&source, access, &mut unvalued).await?;
        preflight.run(&named, access, &mut unvalued).await?;
        report.closure.literals = inspected.literals;
        report.closure.lexical_bytes = inspected.lexical_bytes;
        let mut reads = self.selected.map(SelectedReads::new);
        if let Some(reads) = reads.as_mut() {
            let (role, traversal) = (LiteralRole::Source, config.traversal);
            let limit = config.inspection.occurrences();
            reads
                .inspect(&source, access, role, traversal, limit, &mut unvalued)
                .await?;
            reads
                .inspect(&named, access, role, traversal, limit, &mut unvalued)
                .await?;
        }
        report.findings = unvalued.findings;
        let datatypes = unvalued.datatypes;
        let axioms = self
            .seed(store, &named, access, &mut report.closure)
            .await?;
        self.type_terms(
            store,
            (&source, &named),
            access,
            reads.as_mut(),
            Unvalued::Skip,
            &mut report.closure,
        )
        .await?;
        if let Some(reads) = &reads {
            let bytes = reads.report.lexical_bytes;
            report.closure.add(|r| &mut r.lexical_bytes, bytes)?;
        }
        let given = Given {
            source,
            axioms,
            unvalued: datatypes,
        };
        Box::pin(self.repair(store, given, access, sink, &mut report)).await?;
        Ok(report)
    }

    /// Run the rules and value-space inclusion to their common fixpoint behind a
    /// guard, then report the resources in conflicting datatypes.
    async fn repair<S, A, D>(
        &self,
        store: &mut S,
        given: Given<S::Snapshot>,
        access: &A,
        sink: &mut D,
        report: &mut Rdfs12TolerantReport,
    ) -> Result<(), ClosureError<S>>
    where
        S: Rdf12WitnessStore,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
        D: Rdfs12FindingSink<Term = S::Term, Error = S::Error>,
    {
        let (map, limits) = Rdf12SelectedMap::value_map(self.selected);
        let catalogue = ValueCatalogue::resolve(store, map).await?;
        let subclass = store.resolve_iri(&format!("{RDFS}subClassOf")).await;
        let subclass = subclass.map_err(ReasoningError::Storage)?;
        let terms = MappedLiterals { access, map };
        // bounded: one term per witness of the finite catalogue.
        let mut witnesses = Vec::new();
        for id in self.witnesses() {
            let witness = store.resolve_existential_blank(id).await;
            witnesses.push((id, witness.map_err(ReasoningError::Storage)?));
        }
        let rules = DatatypeFacts::new(&catalogue, subclass.clone(), given.unvalued);
        let mut guard = Guard::new(store, access, sink, rules, self.selected);
        for (_, class) in &catalogue.classes {
            let typed = [None, Some(catalogue.rdf_type.clone()), Some(class.clone())];
            let included = [Some(class.clone()), Some(subclass.clone()), None];
            for pattern in [typed, included] {
                let mut rows =
                    Survey::<S::Snapshot, MappedLiterals<'_, A>>::open(&given.source, pattern)
                        .await?;
                while let Some(row) =
                    Survey::<S::Snapshot, MappedLiterals<'_, A>>::read(&terms, &mut rows).await?
                {
                    let literal = terms.is_literal(&row[0]).await;
                    if literal.map_err(ReasoningError::Storage)? {
                        return Err(Rdfs12ClosureError::GeneralizedSource { triple: row });
                    }
                    let refuted = guard.refute_assertion(&row).await;
                    refuted.map_err(ReasoningError::Storage)?;
                }
            }
        }
        // No row that is false under the map alone is among the axioms.
        let mut closed = given.axioms.map(|graph| SoundView {
            graph,
            refuted: Arc::new([]),
        });
        let mut place = 0;
        let closure = loop {
            let mut finished = self.reasoners[place]
                .extend(&mut guard, closed.as_ref(), &mut Reported)
                .await?;
            let run = finished.report;
            report.closure.add(|r| &mut r.inferred, run.inferred)?;
            report
                .closure
                .add(|r| &mut r.structural.inferred, run.inferred)?;
            report
                .closure
                .add(|r| &mut r.structural.matches, run.matches)?;
            let rounds = &mut report.closure.structural.rounds;
            *rounds = rounds.saturating_add(run.rounds);
            let closure = guard.snapshot().await.map_err(ReasoningError::Storage)?;
            let included =
                Self::include(&mut guard, &closure, &catalogue, &terms, limits.inferred()).await?;
            if included == 0 {
                place += 1;
                if place < self.reasoners.len() {
                    // The rules of the next layer have read nothing yet.
                    closed = None;
                    continue;
                }
                self.last_reasoner()
                    .check(&mut guard, &mut finished, &mut Reported)
                    .await?;
                let examined = finished.report.matches - run.matches;
                report
                    .closure
                    .add(|r| &mut r.structural.matches, examined)?;
                break closure;
            }
            report.closure.add(|r| &mut r.inferred, included)?;
            closed = Some(closure);
        };
        let mut typed = TypedResources::new(&closure, &catalogue, &terms);
        while let Some(resource) = typed.next().await? {
            // A conflict of a witness follows from a false inclusion, reported above.
            if witnesses.iter().any(|(_, term)| *term == resource.term) {
                continue;
            }
            if !resource.typing.has_common_value() {
                let recorded = guard
                    .record(Rdfs12Finding::EmptyValueIntersection {
                        member: resource.term,
                        datatypes: resource.typing,
                    })
                    .await;
                recorded.map_err(ReasoningError::Storage)?;
            } else if catalogue.confines(resource.typing) {
                report.closure.add(|r| &mut r.confined, 1)?;
            }
        }
        let survey = Survey {
            source: &closure,
            typed: &closure,
            closure: &closure,
            catalogue: &catalogue,
            terms: &terms,
        };
        for (id, witness) in &witnesses {
            if *id == Rdf12ExistentialAxiomId::Rdfs14a {
                report.closure.propositions =
                    survey.proposition_typings(&mut guard, witness).await?;
            }
        }
        report.findings += guard.findings;
        Ok(())
    }

    /// Type each resource by the datatypes that its own typings entail.
    async fn include<S, C, A>(
        store: &mut S,
        closure: &SoundView<C>,
        catalogue: &ValueCatalogue<S::Term>,
        terms: &A,
        maximum: u64,
    ) -> Result<u64, ClosureError<S>>
    where
        S: ReasoningStore,
        C: TripleSource<Term = S::Term, Error = S::Error>,
        A: ValueTerms<Term = S::Term, Error = S::Error>,
    {
        let mut included = 0;
        let mut typed = TypedResources::new(closure, catalogue, terms);
        while let Some(resource) = typed.next().await? {
            let typing = resource.typing;
            for datatype in catalogue.supported(typing).iter() {
                if typing.contains(datatype) {
                    continue;
                }
                if included == maximum {
                    return Err(ValueModelError::InferredLimit.into());
                }
                let class = catalogue.class(datatype).clone();
                let inference = Inference {
                    triple: [resource.term.clone(), catalogue.rdf_type.clone(), class],
                    evidence: Evidence::ValueSpaceInclusion { datatype, typing },
                };
                let novel = store.insert_inferred(inference).await;
                included += u64::from(novel.map_err(ReasoningError::Storage)?);
            }
        }
        Ok(included)
    }
}
