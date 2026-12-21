use super::{
    ExecutionProfile, Limit, ReasoningError, ReasoningStore, RoundStep, RuleRound, RunLimits,
    RunReport, Staging, TripleSource,
    plan::Clause,
    rule_join::{Drive, RuleJoin, unbound},
};

/// One native, storage-independent executor for the named RDF/RDFS profiles.
pub struct Reasoner {
    profile: ExecutionProfile,
    limits: RunLimits,
}

impl Reasoner {
    /// Select an exact supported profile and explicit resource limits.
    pub const fn new(profile: ExecutionProfile, limits: RunLimits) -> Self {
        Self { profile, limits }
    }
    /// Exact selected execution contract.
    pub const fn profile(&self) -> ExecutionProfile {
        self.profile
    }
    /// Implementation package version to record alongside input/profile identity.
    pub const fn implementation_version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }
    /// Compiled semantic rule catalogue identity for inference provenance.
    pub const fn rule_catalogue(&self) -> &'static str {
        rdf_reasoning::RULE_CATALOGUE_ID
    }

    /// Derive into caller-owned scratch until a fixpoint, retaining bounded state.
    ///
    /// Each round reads an immutable view; inserted tuples become join inputs next
    /// round. The first round applies every rule to the whole view. A later round
    /// derives only what needs at least one tuple added by the round before, when
    /// the view offers [`TripleSource::scan_added`].
    ///
    /// Memory is at most fourteen clauses and, per join, a fixed number of premise
    /// rows and open cursors. Stores must implement indexed probes and disk spill.
    ///
    /// # Errors
    /// Cancellation, resource exhaustion, unsupported shared rule shapes or any
    /// storage failure abort the run. Staged output must then be discarded.
    pub async fn run<S: ReasoningStore>(
        &self,
        store: &mut S,
    ) -> Result<RunReport, ReasoningError<S::Error>> {
        self.extend(store, None).await
    }

    /// Like [`Self::run`], for a store in which `closed`, an earlier snapshot, was
    /// already a fixpoint of the same rules. Only later tuples are new premises.
    pub(crate) async fn extend<S: ReasoningStore>(
        &self,
        store: &mut S,
        closed: Option<&S::Snapshot>,
    ) -> Result<RunReport, ReasoningError<S::Error>> {
        Self::check_cancelled(store)?;
        // bounded: the executable shared selections contain at most fourteen clauses.
        let mut clauses = Vec::with_capacity(self.profile.rules().len());
        for &rule in self.profile.rules() {
            clauses.push(Clause::compile(rule, store).await?);
        }
        let mut report = RunReport::default();
        let mut staging = Staging::new(self.limits.inferred);
        let mut previous: Option<S::Snapshot> = None;
        loop {
            Self::check_cancelled(store)?;
            if report.rounds == self.limits.rounds.get() {
                return Err(ReasoningError::LimitExceeded(Limit::Rounds));
            }
            report.rounds += 1;
            let view = store.snapshot().await.map_err(ReasoningError::Storage)?;
            let round = Round {
                view: &view,
                earlier: previous.as_ref().or(closed),
            };
            let bulk = RuleRound {
                clauses: &clauses,
                view: round.view,
                earlier: round.earlier,
                hidden: std::sync::Arc::new([]),
                review: None,
            };
            let in_bulk = store.begin_round(bulk).await;
            let in_bulk = in_bulk.map_err(ReasoningError::Storage)?;
            let mut unfinished = in_bulk;
            while unfinished {
                match store.next_step().await.map_err(ReasoningError::Storage)? {
                    RoundStep::Review(inference) => staging.stage(store, inference).await?,
                    RoundStep::Done { matches } => {
                        report.matches = report.matches.saturating_add(matches);
                        if report.matches > self.limits.matches.get() {
                            return Err(ReasoningError::LimitExceeded(Limit::Matches));
                        }
                        unfinished = false;
                    }
                }
            }
            for clause in clauses.iter().filter(|_| !in_bulk) {
                let mut join = RuleJoin {
                    clause,
                    store,
                    staging: &mut staging,
                    examined: &mut report.matches,
                    limit: self.limits.matches,
                };
                round.apply(&mut join).await?;
            }
            staging.settle(store).await?;
            Self::check_cancelled(store)?;
            if staging.inferred() == report.inferred {
                return Ok(report);
            }
            report.inferred = staging.inferred();
            previous = Some(view);
        }
    }

    fn check_cancelled<S: ReasoningStore>(store: &S) -> Result<(), ReasoningError<S::Error>> {
        if store.is_cancelled() {
            Err(ReasoningError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// The views of one round.
struct Round<'a, P> {
    /// Every tuple known at the start of the round.
    view: &'a P,
    /// A view on which every rule was applied before.
    earlier: Option<&'a P>,
}
impl<P: TripleSource> Round<'_, P> {
    /// Derive every consequence that `earlier` alone does not have.
    async fn apply<S>(&self, join: &mut RuleJoin<'_, S>) -> Result<(), ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = P::Term, Error = P::Error, Snapshot = P>,
    {
        let patterns = join.clause.body.patterns();
        if let Some(earlier) = self.earlier {
            for (atom, pattern) in patterns.iter().enumerate() {
                let added = self.view.scan_added(earlier, pattern.probe(&unbound()));
                let Some(rows) = added.await.map_err(ReasoningError::Storage)? else {
                    return self.apply_to_all(join).await;
                };
                // A pair of two new tuples is found from the first atom only: from
                // the second one, the first reads the earlier view.
                let other = if atom == 0 { self.view } else { earlier };
                join.run(Drive { atom, other }, rows).await?;
            }
            return Ok(());
        }
        self.apply_to_all(join).await
    }
    async fn apply_to_all<S>(
        &self,
        join: &mut RuleJoin<'_, S>,
    ) -> Result<(), ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = P::Term, Error = P::Error, Snapshot = P>,
    {
        let first = join.clause.body.patterns()[0].probe(&unbound());
        let rows = self.view.scan(first).await;
        let rows = rows.map_err(ReasoningError::Storage)?;
        let drive = Drive {
            atom: 0,
            other: self.view,
        };
        join.run(drive, rows).await
    }
}
