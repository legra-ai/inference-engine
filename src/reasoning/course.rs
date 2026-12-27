//! Runs a program in layers, together with other rules.
//!
//! The rules of most layers have one common result. Such a layer is a fixpoint with the other
//! rules. The rules of the others run in steps, as SHACL says (ADR 0026): before each step the
//! other rules are at their fixpoint, all rules of the step read the same facts, and what they
//! conclude is there for the next step.
use super::{
    Conclusions, EqualityConflicts, LayeredProgram, Limit, Reasoner, ReasoningError,
    ReasoningStore, RuleProgram, RunReport, Staging,
    engine::Closed,
    join::Matches,
    program::{Layer, ResolvedProgram},
    round::Round,
};
use std::sync::Arc;

/// The executors of all layers.
#[derive(Clone)]
pub(crate) struct LayeredReasoner {
    /// At least one.
    // bounded: the layers of one finite program.
    layers: Vec<LayerReasoner>,
    /// Everything that the layers mention.
    whole: Option<Arc<RuleProgram>>,
}
#[derive(Clone)]
struct LayerReasoner {
    /// Its rules go on until nothing is new, before each step.
    reasoner: Reasoner,
    /// The step before all others, whose conclusions are gone after the layer.
    expected: Option<Arc<RuleProgram>>,
    /// The steps that are made one time.
    // bounded: the rules of one finite program, as `repeated`.
    once: Vec<Arc<RuleProgram>>,
    repeated: Vec<Arc<RuleProgram>>,
}
impl From<Reasoner> for LayeredReasoner {
    fn from(reasoner: Reasoner) -> Self {
        Self {
            layers: vec![LayerReasoner::fixpoint(reasoner)],
            whole: None,
        }
    }
}
impl LayerReasoner {
    const fn fixpoint(reasoner: Reasoner) -> Self {
        Self {
            reasoner,
            expected: None,
            once: Vec::new(),
            repeated: Vec::new(),
        }
    }
}
impl LayeredReasoner {
    /// Apply the rules of `reasoner` and those of a program, layer by layer. The rules of
    /// `reasoner` go on in each of them.
    pub fn new(reasoner: &Reasoner, program: &LayeredProgram) -> Self {
        let layers = program.layers().iter();
        let layers = layers.map(|layer| match layer {
            Layer::Together(program) => {
                LayerReasoner::fixpoint(reasoner.clone().with_program(program))
            }
            Layer::InSteps {
                expected,
                once,
                repeated,
            } => LayerReasoner {
                reasoner: reasoner.clone(),
                expected: expected.clone(),
                once: once.clone(),
                repeated: repeated.clone(),
            },
        });
        Self {
            layers: layers.collect(),
            whole: Some(program.whole().clone()),
        }
    }
    pub fn first(&self) -> &Reasoner {
        &self.layers[0].reasoner
    }
    pub fn last(&self) -> &Reasoner {
        let last = self.layers.last();
        &last.expect("there is at least one layer").reasoner
    }
    /// Start with a store. `closed` is an earlier snapshot that was already a fixpoint of the
    /// first layer.
    pub fn course<S: ReasoningStore>(&self, closed: Option<S::Snapshot>) -> Course<'_, S> {
        Course {
            all: self,
            place: 0,
            closed,
            steps: self.layers[0].steps().collect(),
            next: 0,
            changes: 0,
            rounds: 0,
            pending: RunReport::default(),
            merged: false,
        }
    }
}
impl LayerReasoner {
    fn steps<S: ReasoningStore>(&self) -> impl Iterator<Item = Step<'_, S>> {
        let expected = self.expected.iter().map(|one| (one, Conclusions::Expected));
        let others = self.once.iter().chain(&self.repeated);
        let others = others.map(|one| (one, Conclusions::Lasting));
        expected.chain(others).map(|(program, conclusions)| Step {
            program,
            conclusions,
            starts_over: program.starts_over().collect(),
            resolved: None,
            read: None,
            seen: None,
        })
    }
    /// How many steps are made one time.
    fn once(&self) -> usize {
        self.once.len() + usize::from(self.expected.is_some())
    }
}

/// Where a run is. The caller closes the store with [`Self::close`], does what else belongs to
/// its fixpoint, and then lets the course [`advance`](Self::advance), until that is done.
pub(crate) struct Course<'a, S: ReasoningStore> {
    all: &'a LayeredReasoner,
    place: usize,
    /// What the rules of the present layer have read, but for those in steps.
    closed: Option<S::Snapshot>,
    /// The steps of the present layer.
    // bounded: the rules of one finite program.
    steps: Vec<Step<'a, S>>,
    /// The step to make next.
    next: usize,
    /// How often there were new facts in this layer. A step that has read all of them has
    /// nothing to do.
    changes: u64,
    /// How often the steps of this layer were made.
    rounds: u32,
    /// What the steps did that no report has yet.
    pending: RunReport,
    merged: bool,
}
impl<S: ReasoningStore> Course<'_, S> {
    /// Apply the rules of the present layer that are in no step, until nothing is new.
    pub async fn close<C: EqualityConflicts<S>>(
        &mut self,
        store: &mut S,
        conflicts: &mut C,
    ) -> Result<Closed, ReasoningError<S::Error>> {
        let reasoner = &self.all.layers[self.place].reasoner;
        let extended = reasoner.extend(store, self.closed.as_ref(), conflicts);
        let mut closed = Box::pin(extended).await?;
        if closed.report.inferred > 0 {
            self.changes += 1;
        }
        self.merged = closed.merged;
        self.report(&mut closed.report);
        Ok(closed)
    }
    /// The caller added something to a view that was closed. Close it again.
    pub fn go_on_from(&mut self, view: S::Snapshot) {
        self.closed = Some(view);
        self.changes += 1;
    }
    /// Go on after everything is closed, of which `view` is a view. Returns it at the end of the
    /// last layer. Otherwise there is something new, and the store has to be closed again.
    pub async fn advance(
        &mut self,
        store: &mut S,
        view: S::Snapshot,
        closed: &mut Closed,
    ) -> Result<Option<S::Snapshot>, ReasoningError<S::Error>> {
        while let Some(place) = self.due() {
            let limits = self.all.layers[self.place].reasoner.limits;
            // The first steps, or those that are repeated once more.
            if self.next == 0 || place < self.next {
                if self.rounds == limits.rounds.get() {
                    return Err(ReasoningError::LimitExceeded(Limit::Rounds));
                }
                self.rounds += 1;
                self.pending.rounds += 1;
            }
            self.next = place + 1;
            Reasoner::check_cancelled(store)?;
            if let Some(whole) = &self.all.whole
                && whole.find_subclasses(store).await?
            {
                self.changes += 1;
            }
            let mut report = RunReport::default();
            let step = &mut self.steps[place];
            step.seen = Some(self.changes);
            Box::pin(step.run(store, limits, self.merged, &mut report)).await?;
            self.pending.matches = self.pending.matches.saturating_add(report.matches);
            self.pending.rounds = self.pending.rounds.saturating_add(report.rounds);
            if report.inferred > 0 {
                self.pending.inferred += report.inferred;
                self.changes += 1;
                self.closed = Some(view);
                return Ok(None);
            }
        }
        self.place += 1;
        let Some(layer) = self.all.layers.get(self.place) else {
            self.report(&mut closed.report);
            return Ok(Some(view));
        };
        self.steps = layer.steps().collect();
        (self.next, self.changes, self.rounds) = (0, 0, 0);
        // Rules that are new in this layer have read nothing yet. Without steps, some are.
        self.closed = (!self.steps.is_empty()).then_some(view);
        Ok(None)
    }
    /// The next step that can conclude something.
    fn due(&self) -> Option<usize> {
        let once = self.all.layers.get(self.place)?.once();
        if self.next < once {
            return Some(self.next);
        }
        let mut places = (self.next..self.steps.len()).chain(once..self.next.min(self.steps.len()));
        places.find(|place| self.steps[*place].seen != Some(self.changes))
    }
    fn report(&mut self, report: &mut RunReport) {
        let RunReport {
            rounds,
            inferred,
            matches,
        } = std::mem::take(&mut self.pending);
        report.rounds = report.rounds.saturating_add(rounds);
        report.inferred = report.inferred.saturating_add(inferred);
        report.matches = report.matches.saturating_add(matches);
    }
}

/// Some rules that run at the same time.
struct Step<'a, S: ReasoningStore> {
    program: &'a RuleProgram,
    conclusions: Conclusions,
    /// Which of its strata read everything each time.
    // bounded: the rules of one finite program.
    starts_over: Vec<bool>,
    resolved: Option<ResolvedProgram<S::Term>>,
    /// The facts that its rules have read.
    read: Option<S::Snapshot>,
    /// The number of changes that its rules have seen.
    seen: Option<u64>,
}
impl<S: ReasoningStore> Step<'_, S> {
    async fn run(
        &mut self,
        store: &mut S,
        limits: super::RunLimits,
        merged: bool,
        report: &mut RunReport,
    ) -> Result<(), ReasoningError<S::Error>> {
        self.program.evaluate_queries(store).await?;
        let resolved = self.program.resolve(store).await?;
        let is_first = self.resolved.is_none();
        if self.resolved.as_ref() != Some(&resolved) {
            // Its rules now also mean facts that they have read.
            self.read = None;
        }
        let resolved = self.resolved.insert(resolved);
        let mut staging = Staging::new(limits.inferred);
        let mut view = store.snapshot().await.map_err(ReasoningError::Storage)?;
        store.record_conclusions(Some(self.conclusions));
        let mut has_defined = false;
        for (stage, starts_over) in resolved.stages.iter().zip(&self.starts_over) {
            if has_defined {
                // The same facts, with the groups that the last stratum made.
                view = store.snapshot().await.map_err(ReasoningError::Storage)?;
            }
            has_defined = !stage.defining.all.is_empty();
            let earlier = self.read.as_ref().filter(|_| !starts_over);
            Round::new(&view, earlier, merged)
                .derive(store, &stage, limits, &mut staging, report)
                .await?;
            // Each round leads one step further.
            while stage.follows_paths() && self.program.found_paths(store) {
                Reasoner::check_cancelled(store)?;
                if report.rounds == limits.rounds.get() {
                    return Err(ReasoningError::LimitExceeded(Limit::Rounds));
                }
                report.rounds += 1;
                let next = store.snapshot().await.map_err(ReasoningError::Storage)?;
                let earlier = std::mem::replace(&mut view, next);
                Round::new(&view, Some(&earlier), merged)
                    .derive(store, &stage, limits, &mut staging, report)
                    .await?;
            }
        }
        if is_first {
            for fact in &resolved.facts {
                staging.found(store, fact, fact.unbound()).await?;
            }
        }
        staging.settle(store).await?;
        store.record_conclusions(None);
        report.inferred = staging.inferred();
        self.read = Some(view);
        Ok(())
    }
}
