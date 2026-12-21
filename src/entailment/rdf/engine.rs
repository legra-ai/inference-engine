use super::{
    Rdf12EntailmentConfig, Rdf12EntailmentError, Rdf12EntailmentOutcome, Rdf12EntailmentReport,
    Rdf12Refutation, Rdf12SelectedMap,
    admission::{Admitted, Rdf12Admission},
    selected::{MembershipTyper, SelectedReads, Unvalued},
};
use crate::{
    entailment::{IriTermAccess, SimpleEntailment},
    reasoning::{
        ConflictSink, LexicalViolation, LiteralOccurrence, LiteralRole, LiteralTermAccess,
        NumericDatatypeConflictChecker, Rdf12AxiomSeeder, Rdf12ContainerAccess,
        Rdf12DatatypeConflictChecker, Rdf12LiteralOccurrences, Rdf12LiteralPreflight,
        Rdf12LiteralTyper, Rdf12OccurrenceCursor, Rdf12OccurrenceTyper, Rdf12SourceDiagnostic,
        Rdf12SourceDiagnosticSink, Rdf12WitnessStore, Rdfs12SourceError, Rdfs12SourceReport,
        ReasoningError, ReasoningStore, TripleSource,
    },
};
use rdf_reasoning::{
    Rdf12AxiomId, Rdf12ContainerProperty, Rdf12Datatype, Rdf12ExistentialAxiomId,
    RdfDatatypeIntersection,
};
use std::{error::Error, marker::PhantomData};

/// Decide RDF 1.2 entailment for triple-term-free RDF graphs under the
/// mandatory default datatype map (`xsd:string`, `rdf:langString`,
/// `rdf:dirLangString`).
///
/// The source is inconsistent exactly when it has an ill-typed recognized
/// literal or a member typed by two of the pairwise disjoint default datatypes.
/// Otherwise the closure is the source plus the finite RDF axioms, the RDF axiom
/// of `rdf:_1` and of every container IRI appearing in source or target, one
/// `rdfD1a` witness per default datatype, GrdfD1 typing of every source literal
/// and `rdfD2` typing of every source predicate. No rule applies to that
/// closure again: every new triple uses `rdf:type`, already a typed property,
/// and has no literal object.
///
/// Completeness: interpret every closure term by itself, except that each
/// non-literal term typed by a default datatype denotes a fresh distinct value
/// of that datatype's infinite value space; every unnamed value of a default
/// datatype is typed by it and by nothing else. IEXT is the closure, IP the
/// `rdf:Property` members. This satisfies every RDF condition, the RDF axioms
/// and the datatype iff-condition, and a target triple holds in it exactly
/// when the closure matches it: an unnamed value only appears in its single
/// typing triple, which the matching `rdfD1a` witness also has. A failed simple
/// match is therefore a verified countermodel. A target with an ill-typed
/// recognized literal has no model at all.
///
/// Memory is bounded by the configured traversal depth, matching caps and one
/// literal buffer; every graph is streamed and all closure facts go to the
/// caller's spilled scratch store.
pub struct Rdf12Entailment {
    pub(super) config: Rdf12EntailmentConfig,
    pub(super) selected: Option<Rdf12SelectedMap>,
}
impl Rdf12Entailment {
    /// Configure every phase explicitly, under the mandatory map only.
    pub const fn new(config: Rdf12EntailmentConfig) -> Self {
        Self {
            config,
            selected: None,
        }
    }

    /// Extend the datatype map with explicitly selected datatypes.
    ///
    /// Every selected source literal, nested triple-term literals included, is
    /// read through EOF before admission; an ill-typed one makes the source
    /// inconsistent. Each recognized source literal is typed by every selected
    /// datatype, and by `xsd:string`, whose value space contains its value; each
    /// selected datatype gets one `rdfD1a` witness; members of two disjoint
    /// spaces are contradictions; and target matching compares literal values.
    /// Every profile region of the map gets an intersection witness, and a
    /// source resource typed by mapped datatypes denotes a value: free
    /// resources a fresh value, constrained ones every enumerated value
    /// assignment, bounded by the map's `ValueModelLimits`.
    #[must_use]
    pub fn with_selected(mut self, selected: Rdf12SelectedMap) -> Self {
        self.selected = (!selected.selection().is_empty()).then_some(selected);
        self
    }

    /// Admit both graphs, check source consistency, close the source towards the
    /// target in `store` and decide by consistent matching.
    ///
    /// `store` must initially contain exactly the selected asserted source and no
    /// inferred state; it remains caller-owned, unpublished scratch. All terms
    /// share one identity domain with scoped, standardized-apart blanks and
    /// case-insensitive language-tag identity. Source diagnostics stream into
    /// `sink`; the source is inconsistent when any is recorded.
    ///
    /// # Errors
    /// Storage, metadata, cancellation or exhausted budgets abort the attempt;
    /// discard the scratch store. Budget exhaustion is never non-entailment.
    pub async fn run<S, E, A, D>(
        &self,
        store: &mut S,
        target: &E,
        access: &A,
        sink: &mut D,
    ) -> Result<Rdf12EntailmentOutcome<S::Term>, Rdf12EntailmentError<S::Term, S::Error>>
    where
        S: Rdf12WitnessStore,
        E: TripleSource<Term = S::Term, Error = S::Error>,
        A: IriTermAccess<Term = S::Term, Error = S::Error>
            + LiteralTermAccess<Term = S::Term, Error = S::Error>
            + Rdf12ContainerAccess<Term = S::Term, Error = S::Error>,
        D: Rdf12SourceDiagnosticSink<Term = S::Term, Error = S::Error>,
    {
        let config = self.config;
        let source = store.snapshot().await.map_err(Self::storage)?;
        let mut seeds = Rdf12AxiomSeeder::new(config.axioms);
        let mut report = Rdf12EntailmentReport::default();
        let mut reads = self.selected.map(SelectedReads::new);
        // Ill-typed literals, also inside triple terms, make the source
        // inconsistent before any admission restriction applies.
        let inspected =
            Rdf12LiteralPreflight::new(config.traversal, config.inspection, LiteralRole::Source)
                .run(&source, access, sink)
                .await?;
        report.add_literals(&inspected)?;
        let mut ill_typed = inspected.diagnostics != 0;
        if let Some(reads) = reads.as_mut() {
            ill_typed |= reads
                .inspect_source(&source, access, sink, config.traversal, config.inspection)
                .await?;
            report.selected = reads.report;
        }
        if ill_typed {
            return Ok(Rdf12EntailmentOutcome::Inconsistent(report));
        }
        for (role, count) in [
            (LiteralRole::Source, &mut report.source_occurrences),
            (LiteralRole::TargetContext, &mut report.target_occurrences),
        ] {
            let admission = Rdf12Admission {
                traversal: config.traversal,
                iri_bytes: config.iri_bytes,
            };
            let admitted = if role == LiteralRole::Source {
                admission
                    .run(&source, role, store, access, &mut seeds)
                    .await?
            } else {
                admission
                    .run(target, role, store, access, &mut seeds)
                    .await?
            };
            match admitted {
                Admitted::Accepted(occurrences) => *count = occurrences,
                Admitted::Unsupported {
                    restriction,
                    occurrence,
                } => {
                    return Ok(Rdf12EntailmentOutcome::Unsupported {
                        restriction,
                        occurrence,
                    });
                }
            }
        }
        self.seed(store, &mut seeds).await?;
        report.seeded = seeds.inferred();
        report.inferred = self.close(store, &source, access).await?;
        if let Some(reads) = reads.as_mut() {
            let typed = MembershipTyper {
                reads,
                traversal: config.traversal,
                occurrences: config.literals.occurrences(),
                inferred: config.literals.inferred(),
                unvalued: Unvalued::Refuse,
            }
            .run(store, &source, access)
            .await?;
            report.inferred = report
                .inferred
                .checked_add(typed)
                .ok_or(Rdf12EntailmentError::CounterOverflow)?;
            report.selected = reads.report;
        }
        let conflicts = Rdf12DatatypeConflictChecker::new(config.conflicts)
            .run(store, LiteralRole::Source, &mut ConflictSink(sink))
            .await
            .map_err(Rdfs12SourceError::Conflicts)?;
        if conflicts.diagnostics != 0 {
            return Ok(Rdf12EntailmentOutcome::Inconsistent(report));
        }
        if let Some(map) = self.selected {
            let conflicts = NumericDatatypeConflictChecker::new(map.selection(), config.conflicts)
                .run(store, LiteralRole::Source, &mut ConflictSink(sink))
                .await
                .map_err(Rdfs12SourceError::Conflicts)?;
            if conflicts.diagnostics != 0 {
                return Ok(Rdf12EntailmentOutcome::Inconsistent(report));
            }
        }
        let Some(mut survey) = self.survey_values(store, access, sink).await? else {
            return Ok(Rdf12EntailmentOutcome::Inconsistent(report));
        };
        report.inferred = report
            .inferred
            .checked_add(survey.resources.inferred)
            .ok_or(Rdf12EntailmentError::CounterOverflow)?;
        let mut target_literals = FirstViolation::default();
        let inspected = Rdf12LiteralPreflight::new(
            config.traversal,
            config.inspection,
            LiteralRole::TargetContext,
        )
        .run(target, access, &mut target_literals)
        .await?;
        report.add_literals(&inspected)?;
        if let Some((occurrence, violation)) = target_literals.first {
            return Ok(Rdf12EntailmentOutcome::NotEntailed {
                report,
                refutation: Rdf12Refutation::IllTypedTargetLiteral {
                    occurrence,
                    violation,
                },
            });
        }
        if let Some(reads) = reads.as_mut()
            && let Some(refutation) = self.inspect_selected_target(reads, target, access).await?
        {
            report.selected = reads.report;
            return Ok(Rdf12EntailmentOutcome::NotEntailed { report, refutation });
        }
        let closure = store.snapshot().await.map_err(Self::storage)?;
        let matching = match reads.as_mut() {
            None => SimpleEntailment::new(config.search)
                .check(&closure, target, access)
                .await
                .map_err(Rdf12EntailmentError::Search)?,
            Some(reads) => {
                let decision = self
                    .decide_models(reads, &mut survey, &source, &closure, target, access)
                    .await?;
                report.selected = reads.report;
                let Some(decision) = decision else {
                    return Ok(Rdf12EntailmentOutcome::Inconsistent(report));
                };
                decision.matching
            }
        };
        report.matching = Some(matching);
        Ok(if matching.entailed {
            Rdf12EntailmentOutcome::Entailed(report)
        } else {
            Rdf12EntailmentOutcome::NotEntailed {
                report,
                refutation: Rdf12Refutation::CanonicalModel,
            }
        })
    }

    // RDF axioms, `rdf:_1` and one `rdfD1a` witness per mapped datatype.
    async fn seed<S: Rdf12WitnessStore>(
        &self,
        store: &mut S,
        seeds: &mut Rdf12AxiomSeeder,
    ) -> Result<(), Rdf12EntailmentError<S::Term, S::Error>> {
        seeds
            .seed_family(store, Rdf12AxiomId::Rdf)
            .await
            .map_err(Rdfs12SourceError::from)?;
        let first =
            Rdf12ContainerProperty::try_new("http://www.w3.org/1999/02/22-rdf-syntax-ns#_1")
                .expect("canonical standard container IRI");
        seeds
            .seed_rdf_container(store, &first)
            .await
            .map_err(Rdfs12SourceError::from)?;
        for &datatype in Rdf12Datatype::ALL {
            seeds
                .seed_existential(store, Rdf12ExistentialAxiomId::RdfD1a(datatype))
                .await
                .map_err(Rdfs12SourceError::from)?;
        }
        for datatype in self.selected.iter().flat_map(|map| map.selection().rules()) {
            seeds
                .seed_existential(store, Rdf12ExistentialAxiomId::SelectedRdfD1a(datatype))
                .await
                .map_err(Rdfs12SourceError::from)?;
        }
        // One witness per profile region: target blanks typed by intersections.
        let regions = self.selected.map(|map| map.selection().mapped().regions());
        for region in regions.into_iter().flatten() {
            let intersection = RdfDatatypeIntersection::try_new(region.profile())
                .expect("a region's values are common to its profile");
            seeds
                .seed_existential(
                    store,
                    Rdf12ExistentialAxiomId::SelectedIntersection(intersection),
                )
                .await
                .map_err(Rdfs12SourceError::from)?;
        }
        Ok(())
    }

    // GrdfD1 over source literals and rdfD2 over source predicates; one pass is
    // the fixpoint because every conclusion is an `rdf:type` triple.
    async fn close<S, G, A>(
        &self,
        store: &mut S,
        source: &G,
        access: &A,
    ) -> Result<u64, Rdf12EntailmentError<S::Term, S::Error>>
    where
        S: ReasoningStore,
        G: TripleSource<Term = S::Term, Error = S::Error>,
        A: LiteralTermAccess<Term = S::Term, Error = S::Error>,
    {
        let config = self.config;
        let roots = source
            .scan([None, None, None])
            .await
            .map_err(Self::storage)?;
        let mut literals =
            Rdf12LiteralOccurrences::new(roots, access, LiteralRole::Source, config.traversal);
        let typed = Rdf12LiteralTyper::new(config.literals, LiteralRole::Source)
            .run(store, &mut literals)
            .await
            .map_err(Rdfs12SourceError::Literals)?;
        let roots = source
            .scan([None, None, None])
            .await
            .map_err(Self::storage)?;
        let mut occurrences =
            Rdf12OccurrenceCursor::new(roots, access, LiteralRole::Source, config.traversal);
        let properties = Rdf12OccurrenceTyper::rdf_source(config.properties)
            .run(store, &mut occurrences)
            .await
            .map_err(Rdfs12SourceError::Occurrences)?;
        typed
            .inferred
            .checked_add(properties.inferred)
            .ok_or(Rdf12EntailmentError::CounterOverflow)
    }

    pub(super) fn storage<T, E>(error: E) -> Rdf12EntailmentError<T, E> {
        Rdfs12SourceError::from(ReasoningError::Storage(error)).into()
    }
}

impl Rdf12EntailmentReport {
    fn add_literals<T, E>(
        &mut self,
        inspected: &Rdfs12SourceReport,
    ) -> Result<(), Rdf12EntailmentError<T, E>> {
        self.literals = self
            .literals
            .checked_add(inspected.literals)
            .ok_or(Rdf12EntailmentError::CounterOverflow)?;
        self.lexical_bytes = self
            .lexical_bytes
            .checked_add(inspected.lexical_bytes)
            .ok_or(Rdf12EntailmentError::CounterOverflow)?;
        Ok(())
    }
}

// bounded: retains only the first target lexical violation.
struct FirstViolation<T, E> {
    first: Option<(LiteralOccurrence<T>, LexicalViolation)>,
    error: PhantomData<fn() -> E>,
}
impl<T, E> Default for FirstViolation<T, E> {
    fn default() -> Self {
        Self {
            first: None,
            error: PhantomData,
        }
    }
}
impl<T, E> Rdf12SourceDiagnosticSink for FirstViolation<T, E>
where
    T: Clone + Eq + Send + Sync,
    E: Error + Send + Sync + 'static,
{
    type Term = T;
    type Error = E;
    async fn record(&mut self, diagnostic: Rdf12SourceDiagnostic<T>) -> Result<(), E> {
        if self.first.is_none()
            && let Rdf12SourceDiagnostic::IllTypedLiteral {
                occurrence,
                violation,
                ..
            } = diagnostic
        {
            self.first = Some((occurrence, violation));
        }
        Ok(())
    }
}
