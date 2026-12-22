use super::{
    EqualityConflicts, Evidence, ExecutionProfile, FirstConflict, Inference, Limit, Premises,
    ReasoningError, ReasoningStore, RoundStep, RuleProgram, RuleRound, RuleSelection, RunLimits,
    RunReport, Staging, TripleSource,
    join::{Joins, Matches},
    program::{Bindings, Rule},
    representatives::Representatives,
};
use std::sync::Arc;

/// One native, storage-independent executor for rule programs over the triples of a
/// graph: one of the named profiles, or a program of the caller.
#[derive(Clone)]
pub struct Reasoner {
    program: Arc<RuleProgram>,
    /// The program without the rules of equality, for a store that keeps
    /// representatives of equal terms. `None` if there are no such rules.
    others: Option<Arc<RuleProgram>>,
    /// The program for a [`RepresentativeStore`], if it differs.
    ///
    /// [`RepresentativeStore`]: super::RepresentativeStore
    pub(super) linking: Option<Arc<RuleProgram>>,
    profile: Option<ExecutionProfile>,
    pub(super) limits: RunLimits,
}

impl Reasoner {
    /// Select an exact supported profile and explicit resource limits.
    #[must_use]
    pub fn new(profile: ExecutionProfile, limits: RunLimits) -> Self {
        Self {
            program: Arc::new(profile.into()),
            others: None,
            linking: None,
            profile: Some(profile),
            limits,
        }
    }
    /// Select a union of rule blocks, with explicit resource limits.
    #[must_use]
    pub fn for_rules(selection: &RuleSelection, limits: RunLimits) -> Self {
        let others = selection.without_equality();
        Self {
            others: others.map(|others| Arc::new((&others).into())),
            linking: selection.linking().map(|r| Arc::new(RuleProgram::of(r))),
            ..Self::for_program(Arc::new(selection.into()), limits)
        }
    }
    /// Select a program of the caller, with explicit resource limits.
    #[must_use]
    pub const fn for_program(program: Arc<RuleProgram>, limits: RunLimits) -> Self {
        Self {
            program,
            others: None,
            linking: None,
            profile: None,
            limits,
        }
    }
    /// The rules that this executor applies.
    #[must_use]
    pub fn program(&self) -> &RuleProgram {
        &self.program
    }
    /// The named profile, unless the program is one of the caller.
    #[must_use]
    pub const fn profile(&self) -> Option<ExecutionProfile> {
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
    /// Memory is the program and, per premise of a join, a fixed number of partial
    /// matches and open cursors. Stores must implement indexed probes and disk spill.
    ///
    /// # Errors
    /// Cancellation, resource exhaustion or any storage failure abort the run. Staged output must then be discarded.
    pub async fn run<S: ReasoningStore>(
        &self,
        store: &mut S,
    ) -> Result<RunReport, ReasoningError<S::Error>> {
        self.extend(store, None, &mut FirstConflict(None)).await
    }

    /// Like [`Self::run`], for a store in which `closed`, an earlier snapshot, was
    /// already a fixpoint of the same rules. Only later tuples are new premises.
    ///
    /// `conflicts` decides about terms that a store cannot make equal.
    pub(crate) async fn extend<S: ReasoningStore>(
        &self,
        store: &mut S,
        closed: Option<&S::Snapshot>,
        conflicts: &mut impl EqualityConflicts<S>,
    ) -> Result<RunReport, ReasoningError<S::Error>> {
        Self::check_cancelled(store)?;
        if let Some(others) = &self.others {
            let run = Representatives::new(self.limits, others, conflicts);
            if let Some(report) = run.extend(store, closed).await? {
                return Ok(report);
            }
        }
        let program = self.program.resolve(store).await?;
        let mut report = RunReport::default();
        let mut staging = Staging::new(self.limits.inferred);
        for fact in &program.facts {
            staging.found(store, fact, fact.unbound()).await?;
        }
        staging.settle(store).await?;
        report.inferred = staging.inferred();
        for rules in &program.strata {
            self.close(store, rules, closed, &mut staging, &mut report)
                .await?;
        }
        Self::check_cancelled(store)?;
        Ok(report)
    }

    /// Apply the rules of one stratum until they derive nothing new.
    async fn close<S: ReasoningStore>(
        &self,
        store: &mut S,
        rules: &[Rule<S::Term>],
        closed: Option<&S::Snapshot>,
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<(), ReasoningError<S::Error>> {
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
            round
                .derive(store, rules, self.limits, staging, report)
                .await?;
            Self::check_cancelled(store)?;
            if staging.inferred() == report.inferred {
                return Ok(());
            }
            report.inferred = staging.inferred();
            previous = Some(view);
        }
    }

    pub(super) fn check_cancelled<S: ReasoningStore>(
        store: &S,
    ) -> Result<(), ReasoningError<S::Error>> {
        if store.is_cancelled() {
            Err(ReasoningError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// The views of one round.
pub(super) struct Round<'a, P> {
    /// Every tuple known at the start of the round.
    pub view: &'a P,
    /// A view on which every rule was applied before.
    pub earlier: Option<&'a P>,
}
impl<P: TripleSource> Round<'_, P> {
    /// Apply every rule once.
    pub async fn derive<S>(
        &self,
        store: &mut S,
        rules: &[Rule<P::Term>],
        limits: RunLimits,
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<(), ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = P::Term, Error = P::Error, Snapshot = P>,
    {
        if !self.in_bulk(store, rules, limits, staging, report).await? {
            for rule in rules {
                let mut joins = Joins {
                    store,
                    matches: staging,
                    examined: &mut report.matches,
                    limit: limits.matches,
                };
                self.apply(rule, &mut joins).await?;
            }
        }
        staging.settle(store).await
    }
    /// Let the store evaluate a round by itself, if it can.
    async fn in_bulk<S>(
        &self,
        store: &mut S,
        rules: &[Rule<P::Term>],
        limits: RunLimits,
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<bool, ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = P::Term, Error = P::Error, Snapshot = P>,
    {
        let bulk = RuleRound {
            rules,
            view: self.view,
            earlier: self.earlier,
            hidden: Arc::new([]),
            review: None,
        };
        let begun = store.begin_round(bulk).await;
        if !begun.map_err(ReasoningError::Storage)? {
            return Ok(false);
        }
        loop {
            match store.next_step().await.map_err(ReasoningError::Storage)? {
                RoundStep::Review(inference) => staging.stage(store, inference).await?,
                RoundStep::Conflict(_) => {
                    unreachable!("the rules of a round make no terms equal")
                }
                RoundStep::Done { matches } => {
                    report.matches = report.matches.saturating_add(matches);
                    if report.matches > limits.matches.get() {
                        return Err(ReasoningError::LimitExceeded(Limit::Matches));
                    }
                    return Ok(true);
                }
            }
        }
    }

    /// Derive every consequence that `earlier` alone does not have.
    async fn apply<S>(
        &self,
        rule: &Rule<P::Term>,
        joins: &mut Joins<'_, S, Staging>,
    ) -> Result<(), ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = P::Term, Error = P::Error, Snapshot = P>,
    {
        let Some(earlier) = self.earlier else {
            return joins.apply(rule, self.view).await;
        };
        for (first, premise) in rule.premises.iter().enumerate() {
            let probe = premise.probe(&rule.unbound());
            let added = self.view.scan_added(earlier, probe).await;
            let Some(rows) = added.map_err(ReasoningError::Storage)? else {
                return joins.apply(rule, self.view).await;
            };
            // A match with several new tuples is found from the first of them only:
            // the premises before it read the earlier view.
            let relation = |premise| if premise < first { earlier } else { self.view };
            joins.apply_from(first, rows, rule, relation).await?;
        }
        Ok(())
    }
}

impl<S: ReasoningStore> Matches<S> for Staging {
    type Error = ReasoningError<S::Error>;
    async fn found(
        &mut self,
        store: &mut S,
        rule: &Rule<S::Term>,
        bindings: Bindings<S::Term>,
    ) -> Result<(), Self::Error> {
        let triple = rule.head.ground(&bindings);
        let premises = rule.evidence(&bindings);
        // Reflexive schema facts make many rules restate one of their premises.
        if premises.contains(&triple) {
            return Ok(());
        }
        let evidence = Evidence::Rule {
            rule: rule.id,
            premises: Premises::new(premises),
        };
        self.stage(store, Inference { triple, evidence }).await
    }
}
