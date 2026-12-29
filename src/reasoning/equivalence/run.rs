//! The rounds of rules and equality together.
use super::{
    RepresentativeStore,
    limits::AtMostOne,
    links::{Failure, Links},
    merging::Merging,
};
use crate::reasoning::{
    EqualityVocabulary, Limit, Reasoner, ReasoningError, RunReport, Staging,
    consistency::FirstViolation, engine::Closed, join::Matches, lists::ListRules,
    program::ResolvedProgram, round::Round,
};

/// What a run knows beside the facts.
struct Names<T> {
    program: ResolvedProgram<T>,
    vocabulary: EqualityVocabulary<T>,
    // bounded: the constants of the rule catalogue.
    constants: Vec<T>,
}
impl<T: Clone + Eq> Names<T> {
    /// `checked` are the names in rules that are not in the program.
    fn new(
        program: ResolvedProgram<T>,
        vocabulary: EqualityVocabulary<T>,
        checked: Vec<T>,
    ) -> Self {
        let EqualityVocabulary {
            rdf_type,
            same_as,
            different_from,
            functional,
            inverse_functional,
            single,
            pairs: _,
        } = vocabulary.clone();
        let mut constants = vec![
            rdf_type,
            same_as,
            different_from,
            functional,
            inverse_functional,
        ];
        for term in program.constants().chain(checked).chain(single.0) {
            if !constants.contains(&term) {
                constants.push(term);
            }
        }
        Self {
            program,
            vocabulary,
            constants,
        }
    }
}

impl Reasoner {
    /// Like [`Self::run`], with one representative for each class of equal terms.
    ///
    /// The rules of the block `owl-equality` state each fact for every member of a
    /// class, so `n` equal terms take `n²` facts. This run states it for the
    /// representative of the class only, with the same rules and an ordinary proof. The
    /// store has afterwards:
    ///
    /// - every fact that follows, about representatives;
    /// - for each other term that it is equal to its representative, and the facts on
    ///   the way to that: a number of facts in proportion to that of the terms;
    /// - what follows from the facts of the input without equality.
    ///
    /// [`Self::state_member_fact`] gives any other fact with its proof.
    ///
    /// # Errors
    /// As for [`Self::run`], and if terms are equal that cannot be. The run is strict: it
    /// does not go on without such an equality, nor after a contradiction.
    pub async fn run_with_representatives<S: RepresentativeStore>(
        &self,
        store: &mut S,
    ) -> Result<RunReport, Failure<S>> {
        let Some(program) = &self.linking else {
            return Ok(self.run(store).await?);
        };
        Self::check_cancelled(store)?;
        if program.is_watched() {
            return Err(ReasoningError::UnsupportedNegation.into());
        }
        let program = program.resolve(store).await?;
        let mut checked = match &self.checks {
            Some(checks) => checks.constants(store).await?,
            None => Vec::new(),
        };
        if let Some(lists) = &self.lists {
            checked.extend(lists.constants(store).await?);
        }
        // Its names are among those of the checks.
        let vocabulary = EqualityVocabulary::resolve(store, false).await?;
        let names = Names::new(program, vocabulary, checked);
        let mut staging = Staging::new(self.limits.inferred());
        let mut report = RunReport::default();
        let mut previous: Option<S::Snapshot> = None;
        let others = self.lists.as_ref().and_then(ListRules::without_keys);
        let mut lists = others.as_ref().map(ListRules::start);
        let mut at_most_one = self.at_most_one(store).await?;
        let mut links = Links {
            store,
            staging: &mut staging,
            vocabulary: &names.vocabulary,
            constants: &names.constants,
        };
        links.unite_values().await?;
        for fact in &names.program.facts {
            staging.found(store, fact, fact.unbound()).await?;
        }
        staging.settle(store).await?;
        loop {
            Self::check_cancelled(store)?;
            if report.rounds == self.limits.rounds.get() {
                return Err(ReasoningError::LimitExceeded(Limit::Rounds).into());
            }
            report.rounds += 1;
            let earlier = previous.as_ref();
            let view = self
                .merge(
                    store,
                    &names,
                    &mut at_most_one,
                    earlier,
                    &mut staging,
                    &mut report,
                )
                .await?;
            report.inferred = staging.inferred();
            let round = Round::new(&view, previous.as_ref(), true);
            for stage in names.program.stages.iter() {
                round
                    .derive(store, &stage, self.limits, &mut staging, &mut report)
                    .await?;
            }
            if let Some(lists) = &mut lists {
                lists
                    .derive(store, &round, self.limits, &mut staging, &mut report)
                    .await?;
            }
            Self::check_cancelled(store)?;
            if staging.inferred() == report.inferred {
                let mut closed = Closed {
                    report,
                    merged: true,
                    malformed: lists.is_some_and(|lists| lists.is_malformed()),
                    has_long_keys: false,
                };
                self.check(store, &mut closed, &mut FirstViolation).await?;
                return Ok(closed.report);
            }
            previous = Some(view);
        }
    }
    async fn at_most_one<S: RepresentativeStore>(
        &self,
        store: &mut S,
    ) -> Result<AtMostOne<S::Term>, Failure<S>> {
        let keys = self.lists.as_ref().and_then(ListRules::keys);
        let (Some(singles), Some(keys)) = (&self.singles, keys) else {
            unreachable!("a selection with equality has these rules");
        };
        Ok(AtMostOne {
            singles: singles.resolve(store).await?,
            keys: keys.start(),
        })
    }
    /// Make terms equal until no fact makes more so. Returns a view of the result.
    async fn merge<S: RepresentativeStore>(
        &self,
        store: &mut S,
        names: &Names<S::Term>,
        at_most_one: &mut AtMostOne<S::Term>,
        earlier: Option<&S::Snapshot>,
        staging: &mut Staging,
        report: &mut RunReport,
    ) -> Result<S::Snapshot, Failure<S>> {
        let mut last: Option<S::Snapshot> = None;
        loop {
            let known = staging.inferred();
            let view = store.snapshot().await.map_err(ReasoningError::Storage)?;
            let mut links = Links {
                store,
                staging,
                vocabulary: &names.vocabulary,
                constants: &names.constants,
            };
            let mut merging = Merging {
                links: &mut links,
                view: &view,
                earlier: last.as_ref().or(earlier),
                examined: &mut report.matches,
                limits: self.limits,
            };
            let merged = merging.unite(at_most_one).await?;
            merging.restate(merged).await?;
            staging.settle(store).await?;
            if staging.inferred() == known {
                return Ok(view);
            }
            last = Some(view);
        }
    }
    /// After [`Self::run_with_representatives`], state a fact about any members of
    /// classes, with the steps that prove it from the fact about their representatives.
    /// The answer is whether the fact follows.
    ///
    /// # Errors
    /// Any failure of the store, and the limit of inferred facts.
    pub async fn state_member_fact<S: RepresentativeStore>(
        &self,
        store: &mut S,
        fact: &[S::Term; 3],
    ) -> Result<bool, Failure<S>> {
        let vocabulary = EqualityVocabulary::resolve(store, false).await?;
        let mut staging = Staging::new(self.limits.inferred());
        let mut links = Links {
            store,
            staging: &mut staging,
            vocabulary: &vocabulary,
            constants: &[],
        };
        let follows = links.state(fact).await?;
        staging.settle(store).await?;
        Ok(follows)
    }
}
