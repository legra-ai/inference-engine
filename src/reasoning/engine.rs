use super::{
    Evidence, ExecutionProfile, Inference, Limit, Premises, ReasoningError, ReasoningStore,
    RunLimits, RunReport, Staging,
    joins::JoinCursor,
    plan::{Body, Clause},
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
    /// Memory is at most fourteen clauses, fixed-size bindings and two active cursors
    /// per join. Each round reads an immutable view; inserted tuples become
    /// join inputs next round. Stores must implement indexed probes and disk spill.
    ///
    /// # Errors
    /// Cancellation, resource exhaustion, unsupported shared rule shapes or any
    /// storage failure abort the run. Staged output must then be discarded.
    pub async fn run<S: ReasoningStore>(
        &self,
        store: &mut S,
    ) -> Result<RunReport, ReasoningError<S::Error>> {
        Self::check_cancelled(store)?;
        // bounded: the executable shared selections contain at most fourteen clauses.
        let mut clauses = Vec::with_capacity(self.profile.rules().len());
        for &rule in self.profile.rules() {
            clauses.push(Clause::compile(rule, store).await?);
        }
        let mut report = RunReport::default();
        let mut staging = Staging::new(self.limits.inferred);
        loop {
            Self::check_cancelled(store)?;
            if report.rounds == self.limits.rounds.get() {
                return Err(ReasoningError::LimitExceeded(Limit::Rounds));
            }
            report.rounds += 1;
            let snapshot = store.snapshot().await.map_err(ReasoningError::Storage)?;
            let before = report.inferred;
            for clause in &clauses {
                self.evaluate(clause, &snapshot, store, &mut staging, &mut report)
                    .await?;
            }
            staging.settle(store).await?;
            report.inferred = staging.inferred();
            Self::check_cancelled(store)?;
            if report.inferred == before {
                return Ok(report);
            }
        }
    }

    async fn evaluate<S: ReasoningStore>(
        &self,
        clause: &Clause<S::Term>,
        source: &S::Snapshot,
        store: &mut S,
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<(), ReasoningError<S::Error>> {
        let mut rows = JoinCursor::new(source, clause.body.patterns());
        while rows
            .next(store, &mut report.matches, self.limits.matches)
            .await?
        {
            let premises = match &clause.body {
                Body::One(_) => {
                    let [first] = rows.premises();
                    Premises::One(first)
                }
                Body::Two(_) => Premises::Two(rows.premises()),
            };
            let triple = clause
                .head
                .ground(rows.bindings())
                .ok_or(ReasoningError::UnsupportedRule(clause.id))?;
            let inference = Inference {
                triple,
                evidence: Evidence::Rule {
                    rule: clause.id,
                    premises,
                },
            };
            staging.stage(store, inference).await?;
        }
        Ok(())
    }

    fn check_cancelled<S: ReasoningStore>(store: &S) -> Result<(), ReasoningError<S::Error>> {
        if store.is_cancelled() {
            Err(ReasoningError::Cancelled)
        } else {
            Ok(())
        }
    }
}
