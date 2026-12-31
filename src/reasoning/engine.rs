use super::{
    EqualityConflicts, EqualityVocabulary, ExecutionProfile, FirstConflict, Limit,
    OwlViolationSink, OwlViolations, ReasoningError, ReasoningStore, RuleBlock, RuleProgram,
    RuleSelection, RunLimits, RunReport, Staging,
    consistency::{Checks, FirstViolation},
    join::Matches,
    lists::{ListRules, Lists},
    program::Stage,
    representatives::Representatives,
    round::Round,
    singles::{SingleRules, Singles},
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
    /// The rules that read lists, if any are selected.
    pub(super) lists: Option<ListRules>,
    /// The rules for restrictions to one value, if any are selected.
    pub(super) singles: Option<SingleRules>,
    /// The rules that find contradictions, if any are selected.
    pub(super) checks: Option<Checks>,
    profile: Option<ExecutionProfile>,
    pub(super) limits: RunLimits,
}

impl Reasoner {
    /// Select an exact supported profile and explicit resource limits.
    ///
    /// Of [`ExecutionProfile::Owl2Rl`] this has the rules only. Without its axioms and
    /// datatypes the run is not OWL 2 RL, so [`Self::profile`] does not name it. The closure
    /// [`Rdfs12Closure::with_profile`](crate::entailment::Rdfs12Closure::with_profile) has
    /// all of it.
    #[must_use]
    pub fn new(profile: ExecutionProfile, limits: RunLimits) -> Self {
        if profile == ExecutionProfile::Owl2Rl {
            return Self::for_rules(&profile.selection(), limits);
        }
        Self {
            program: Arc::new(profile.into()),
            others: None,
            linking: None,
            lists: None,
            singles: None,
            checks: None,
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
            lists: ListRules::new(selection.list_rules()),
            singles: selection
                .contains(RuleBlock::OwlEquality)
                .then(|| SingleRules::new(selection.cardinality_rules())),
            checks: selection
                .contains(RuleBlock::OwlConsistency)
                .then(|| Checks::new(selection.checks(), selection.pair_checks())),
            ..Self::for_program(Arc::new(selection.into()), limits)
        }
    }
    /// The same rules for a run with other limits.
    #[cfg(feature = "engine")]
    pub(crate) fn with_limits(self, limits: RunLimits) -> Self {
        Self { limits, ..self }
    }
    /// Select a program of the caller, with explicit resource limits.
    #[must_use]
    pub const fn for_program(program: Arc<RuleProgram>, limits: RunLimits) -> Self {
        Self {
            program,
            others: None,
            linking: None,
            lists: None,
            singles: None,
            checks: None,
            profile: None,
            limits,
        }
    }
    /// Apply the rules of another program as well, to a common fixpoint. With equality,
    /// equal terms are one term for these rules too.
    ///
    /// The other rules can bring a fact that a negated premise already found to be absent.
    /// The run then fails with [`ReasoningError::NegationOverturned`], since a result in
    /// which a rule used a false premise is wrong.
    ///
    /// [`Self::run_with_representatives`] refuses such a program if its rules look into
    /// triple terms or negate a premise.
    #[must_use]
    pub fn with_program(mut self, program: &RuleProgram) -> Self {
        if self.is_empty() {
            self.program = Arc::new(program.clone());
            return self;
        }
        for named in [
            Some(&mut self.program),
            self.others.as_mut(),
            self.linking.as_mut(),
        ]
        .into_iter()
        .flatten()
        {
            *named = Arc::new(named.extended_by([program]));
        }
        self.profile = None;
        self
    }
    /// The rules of a run in which the store kept representatives, or did not.
    pub(super) fn applied(&self, merged: bool) -> &RuleProgram {
        let others = self.others.as_ref().filter(|_| merged);
        others.unwrap_or(&self.program)
    }
    /// Whether there is no rule at all.
    fn is_empty(&self) -> bool {
        self.program.rules() == 0
            && self.others.is_none()
            && self.lists.is_none()
            && self.singles.is_none()
            && self.checks.is_none()
    }
    /// The rules that this executor applies.
    #[must_use]
    pub fn program(&self) -> &RuleProgram {
        &self.program
    }
    /// The named profile, if this executor does all of it.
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
    /// the view offers [`scan_added`](super::TripleSource::scan_added).
    ///
    /// Memory is the program and, per premise of a join, a fixed number of partial
    /// matches and open cursors. Stores must implement indexed probes and disk spill.
    ///
    /// # Errors
    /// Cancellation, resource exhaustion or any storage failure abort the run, and so do
    /// facts that contradict each other, if the selection has rules that find them.
    /// Staged output must then be discarded.
    pub async fn run<S: ReasoningStore>(
        &self,
        store: &mut S,
    ) -> Result<RunReport, ReasoningError<S::Error>> {
        let mut closed = self.extend(store, None, &mut FirstConflict(None)).await?;
        self.check(store, &mut closed, &mut FirstViolation).await?;
        Ok(closed.report)
    }

    /// Like [`Self::run`], but facts that match an inconsistency rule are handed to
    /// `violations` and do not end the run. They stay, with all that follows from them.
    ///
    /// # Errors
    /// As for [`Self::run`]. Terms that a store with representatives cannot make equal
    /// still end the run.
    pub async fn run_with_violations<S, V>(
        &self,
        store: &mut S,
        violations: &mut V,
    ) -> Result<RunReport, ReasoningError<S::Error>>
    where
        S: ReasoningStore,
        V: OwlViolationSink<Term = S::Term, Error = S::Error>,
    {
        let mut closed = self.extend(store, None, &mut FirstConflict(None)).await?;
        self.check(store, &mut closed, violations).await?;
        Ok(closed.report)
    }

    /// Report the contradictions in the result of a finished run, and what should be a
    /// list there and is none.
    pub(crate) async fn check<S: ReasoningStore>(
        &self,
        store: &mut S,
        closed: &mut Closed,
        violations: &mut impl OwlViolations<S>,
    ) -> Result<(), ReasoningError<S::Error>> {
        self.check_negations(store, closed.merged).await?;
        // Nobody has looked at the lists of keys if a store keeps representatives.
        let unread = self.lists.as_ref().filter(|_| closed.merged);
        let lists = match closed.malformed {
            true => self.lists.clone(),
            false => unread.and_then(ListRules::keys),
        };
        if let Some(lists) = lists {
            let lists = lists.start().with_long_keys(closed.has_long_keys);
            lists.report(store, self.limits, &mut closed.report).await?;
        }
        let Some(checks) = &self.checks else {
            return Ok(());
        };
        let view = store.snapshot().await.map_err(ReasoningError::Storage)?;
        let examined = &mut closed.report.matches;
        let merged = closed.merged;
        let checked = checks.run(store, &view, merged, self.limits, examined, violations);
        Box::pin(checked).await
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
    ) -> Result<Closed, ReasoningError<S::Error>> {
        Self::check_cancelled(store)?;
        let mut staging = Staging::new(self.limits.inferred);
        self.state_facts(store, &mut staging).await?;
        if let Some(others) = &self.others {
            let lists = self.lists.as_ref().and_then(ListRules::without_keys);
            let run = Representatives::new(
                self.limits,
                others,
                lists.as_ref(),
                self.checks.is_some(),
                conflicts,
            );
            if let Some(closed) = Box::pin(run.extend(store, closed, &mut staging)).await? {
                return Ok(closed);
            }
        }
        let program = self.program.resolve(store).await?;
        let mut report = RunReport::default();
        if self.others.is_some() {
            let vocabulary = EqualityVocabulary::resolve(store, false).await?;
            while let Some(fact) = vocabulary.next_equal_values(store).await? {
                staging.stage(store, fact).await?;
            }
        }
        staging.settle(store).await?;
        report.inferred = staging.inferred();
        // Every rule block is positive, so the rules about lists are in the one stratum.
        let mut lists = self.lists.as_ref().map(ListRules::start);
        let singles = match &self.singles {
            Some(singles) => Some(singles.resolve(store).await?),
            None => None,
        };
        let singles = singles.as_ref();
        // What the rules that go on have read.
        let mut read: Option<S::Snapshot> = None;
        self.program.find_subclasses(store).await?;
        for stage in program.stages.iter() {
            let stratum = Stratum {
                program: &self.program,
                stage,
                singles,
                lists: lists.as_mut(),
            };
            let views = [read.as_ref().or(closed), closed];
            let close = self.close(store, stratum, views, &mut staging, &mut report);
            read = Some(close.await?);
        }
        Self::check_cancelled(store)?;
        Ok(Closed {
            report,
            merged: false,
            malformed: lists.is_some_and(|lists| lists.is_malformed()),
            has_long_keys: false,
        })
    }

    /// Stage the facts of the program. They are premises like all others, so they come
    /// first.
    pub(crate) async fn state_facts<S: ReasoningStore>(
        &self,
        store: &mut S,
        staging: &mut Staging,
    ) -> Result<(), ReasoningError<S::Error>> {
        if !self.program.has_facts() {
            return Ok(());
        }
        for fact in &self.program.resolve(store).await?.facts {
            staging.found(store, fact, fact.unbound()).await?;
        }
        staging.settle(store).await
    }
    /// Apply the rules of one stratum until they derive nothing new. The first view has what
    /// the rules that go on from the last stratum have read, and the second one what the new
    /// ones have. Returns a view of the result.
    async fn close<S: ReasoningStore>(
        &self,
        store: &mut S,
        stratum: Stratum<'_, S::Term>,
        [read, closed]: [Option<&S::Snapshot>; 2],
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<S::Snapshot, ReasoningError<S::Error>> {
        let Stratum {
            program,
            stage,
            singles,
            mut lists,
        } = stratum;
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
                earlier: previous.as_ref().or(read),
                earlier_of_new: previous.as_ref().or(closed),
                merged: false,
            };
            round
                .derive(store, &stage, self.limits, staging, report)
                .await?;
            if let Some(singles) = singles {
                singles
                    .derive(store, &round, self.limits, staging, report)
                    .await?;
            }
            if let Some(lists) = &mut lists {
                lists
                    .derive(store, &round, self.limits, staging, report)
                    .await?;
            }
            Self::check_cancelled(store)?;
            let has_paths = program.found_paths(store);
            let is_closed = staging.inferred() == report.inferred && !has_paths;
            if is_closed && !program.find_subclasses(store).await? {
                return Ok(view);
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

/// Rules that are applied until none derives anything new.
struct Stratum<'a, T> {
    program: &'a RuleProgram,
    stage: Stage<'a, T>,
    /// Those for restrictions to one value.
    singles: Option<&'a Singles<T>>,
    /// Those about lists.
    lists: Option<&'a mut Lists<T>>,
}

/// The rules derive nothing new any more.
pub(crate) struct Closed {
    pub report: RunReport,
    /// Whether equal terms have one representative in the store.
    pub merged: bool,
    /// Whether something that a rule expects to be a list is none.
    pub malformed: bool,
    /// Whether the store has compared the members of keys itself, so that these can have any
    /// number of properties.
    pub has_long_keys: bool,
}
