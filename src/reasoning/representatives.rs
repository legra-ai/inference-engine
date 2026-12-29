//! The rounds of a program over a store that keeps representatives of equal terms.
use super::{
    EqualityConflicts, EqualityRound, Limit, Reasoner, ReasoningError, ReasoningStore, RoundStep,
    RuleProgram, RunLimits, RunReport, Staging, engine::Closed, equality::EqualityVocabulary,
    lists::ListRules, program::ResolvedProgram, round::Round,
};

/// Applies the rules of a program to a common fixpoint with equality.
///
/// The store works out equality before each round, so rules only meet
/// representatives. Their constants are representatives as well: with
/// `ex:F owl:sameAs owl:FunctionalProperty`, a rule about the one is about the other.
pub(super) struct Representatives<'a, C> {
    limits: RunLimits,
    program: &'a RuleProgram,
    lists: Option<&'a ListRules>,
    /// Whether the members of an `owl:AllDifferent` stay apart.
    apart: bool,
    conflicts: &'a mut C,
}
/// What the constants of the rules and of equality are at the moment.
#[derive(Eq, PartialEq)]
struct Constants<T> {
    program: ResolvedProgram<T>,
    vocabulary: EqualityVocabulary<T>,
}
impl<T: Clone + Eq> Constants<T> {
    async fn resolve<S>(
        store: &mut S,
        program: &RuleProgram,
        apart: bool,
    ) -> Result<Self, ReasoningError<S::Error>>
    where
        S: ReasoningStore<Term = T>,
    {
        Ok(Self {
            program: program.resolve(store).await?,
            vocabulary: EqualityVocabulary::resolve(store, apart).await?,
        })
    }
}
impl<'a, C> Representatives<'a, C> {
    pub const fn new(
        limits: RunLimits,
        program: &'a RuleProgram,
        lists: Option<&'a ListRules>,
        apart: bool,
        conflicts: &'a mut C,
    ) -> Self {
        Self {
            limits,
            program,
            lists,
            apart,
            conflicts,
        }
    }
    /// As for [`Reasoner::extend`]. `None` if the store does not keep representatives.
    pub async fn extend<S>(
        mut self,
        store: &mut S,
        closed: Option<&S::Snapshot>,
        staging: &mut Staging,
    ) -> Result<Option<Closed>, ReasoningError<S::Error>>
    where
        S: ReasoningStore,
        C: EqualityConflicts<S>,
    {
        let mut constants = Constants::resolve(store, self.program, self.apart).await?;
        let mut report = RunReport::default();
        let mut previous: Option<S::Snapshot> = None;
        let mut closed = closed;
        // What the rules that are new in this stage have read, if that differs.
        let mut read_by_new = Some(closed);
        let mut place = 0;
        let mut lists = self.lists.map(ListRules::start);
        self.program.find_subclasses(store).await?;
        loop {
            Reasoner::check_cancelled(store)?;
            if report.rounds == self.limits.rounds.get() {
                return Err(ReasoningError::LimitExceeded(Limit::Rounds));
            }
            let round = EqualityRound {
                vocabulary: constants.vocabulary.clone(),
                earlier: previous.as_ref().or(closed),
                review: None,
            };
            if !self.equate(store, round, staging, &mut report).await? {
                return Ok(None);
            }
            let now = Constants::resolve(store, self.program, self.apart).await?;
            if now != constants {
                // A rule now also means facts that it has read, and so has equality.
                constants = now;
                (previous, closed) = (None, None);
                read_by_new = Some(None);
                continue;
            }
            report.rounds += 1;
            report.inferred = staging.inferred();
            let view = store.snapshot().await.map_err(ReasoningError::Storage)?;
            let earlier = previous.as_ref().or(closed);
            let round = Round {
                view: &view,
                earlier,
                earlier_of_new: read_by_new.unwrap_or(earlier),
                merged: true,
            };
            let stages = &constants.program.stages;
            if place < stages.len() {
                round
                    .derive(
                        store,
                        &stages.stage(place),
                        self.limits,
                        staging,
                        &mut report,
                    )
                    .await?;
            }
            if let Some(lists) = &mut lists {
                lists
                    .derive(store, &round, self.limits, staging, &mut report)
                    .await?;
            }
            Reasoner::check_cancelled(store)?;
            let has_paths = self.program.found_paths(store);
            let is_closed = staging.inferred() == report.inferred && !has_paths;
            report.inferred = staging.inferred();
            read_by_new = None;
            previous = Some(view);
            if !is_closed || self.program.find_subclasses(store).await? {
                continue;
            }
            place += 1;
            if place >= constants.program.stages.len() {
                return Ok(Some(Closed {
                    report,
                    merged: true,
                    malformed: lists.is_some_and(|lists| lists.is_malformed()),
                    has_long_keys: true,
                }));
            }
            // The rules of the next stage have read what was closed before this run.
            read_by_new = Some(closed);
        }
    }
    /// Let the store make terms equal.
    async fn equate<S>(
        &mut self,
        store: &mut S,
        round: EqualityRound<'_, S::Snapshot>,
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<bool, ReasoningError<S::Error>>
    where
        S: ReasoningStore,
        C: EqualityConflicts<S>,
    {
        let begun = store.begin_equality(round).await;
        if !begun.map_err(ReasoningError::Storage)? {
            return Ok(false);
        }
        loop {
            match store.next_step().await.map_err(ReasoningError::Storage)? {
                RoundStep::Review(inference) => staging.stage(store, inference).await?,
                RoundStep::Conflict(conflict) => self.conflicts.record(store, conflict).await?,
                RoundStep::Done { matches } => {
                    report.matches = report.matches.saturating_add(matches);
                    if report.matches > self.limits.matches.get() {
                        return Err(ReasoningError::LimitExceeded(Limit::Matches));
                    }
                    staging.settle(store).await?;
                    return Ok(true);
                }
            }
        }
    }
}
