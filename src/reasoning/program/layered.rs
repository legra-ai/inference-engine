//! Programs that run one after the other.
use super::{Relation, Rule, RuleProgram, union::Numbering};
use std::sync::Arc;

/// The rules of a caller, in layers. The next layer starts when the ones before it are
/// complete, and these do not go on with what it concludes.
///
/// A layer is not the same as a stratum. Rules of a stratum can go on in the later ones, and
/// the strata of all layers together are no program that gives the same result.
#[derive(Clone, Debug)]
pub(crate) struct LayeredProgram {
    /// At least one. They share their constants and relations.
    // bounded: the rules of one finite rule set.
    layers: Vec<Layer<Arc<RuleProgram>>>,
    /// Everything that the layers mention.
    whole: Arc<RuleProgram>,
    /// Whether some facts of the run are no result of it.
    takes_back: bool,
}
/// The rules of one layer.
#[derive(Clone, Debug)]
pub(crate) enum Layer<P> {
    /// They have one common result, whatever the order in which they run.
    Together(P),
    /// They run in steps. Every rule of a step reads the facts that there are when the step
    /// starts, and a conclusion stays also if a `NOT` of its rule becomes false. Each program is
    /// one of [`RuleProgram::step`].
    InSteps {
        /// One more step before all others. What it concludes is gone after this layer.
        expected: Option<P>,
        /// The steps that are made one time, before the others.
        // bounded: the rules of one finite rule set, as `repeated`.
        once: Vec<P>,
        /// Those that are made again, in this order, until none concludes anything new.
        repeated: Vec<P>,
    },
}
impl<P> Layer<P> {
    pub fn programs(&self) -> impl Iterator<Item = &P> {
        let (expected, first, second) = match self {
            Self::Together(program) => (None, std::slice::from_ref(program), &[][..]),
            Self::InSteps {
                expected,
                once,
                repeated,
            } => (expected.as_ref(), once.as_slice(), repeated.as_slice()),
        };
        expected.into_iter().chain(first).chain(second)
    }
    fn map<Q>(&self, mut change: impl FnMut(&P) -> Q) -> Layer<Q> {
        match self {
            Self::Together(program) => Layer::Together(change(program)),
            Self::InSteps {
                expected,
                once,
                repeated,
            } => Layer::InSteps {
                expected: expected.as_ref().map(&mut change),
                once: once.iter().map(&mut change).collect(),
                repeated: repeated.iter().map(&mut change).collect(),
            },
        }
    }
}
impl LayeredProgram {
    /// Number the constants and the relations of all layers together.
    pub fn new(layers: &[Layer<RuleProgram>]) -> Self {
        if let [Layer::Together(layer)] = layers {
            return Arc::new(layer.clone()).into();
        }
        let programs = layers.iter().flat_map(Layer::programs);
        let (programs, whole) = RuleProgram::numbered_together(programs);
        let mut programs = programs.into_iter().map(Arc::new);
        let mut numbered = |_: &_| programs.next().expect("each program is numbered");
        Self {
            layers: layers
                .iter()
                .map(|layer| layer.map(&mut numbered))
                .collect(),
            whole: Arc::new(whole),
            takes_back: false,
        }
    }
    /// The same program, of which some facts are no result: those that a layer expects, or that
    /// its rules mark as temporary. Every layer has to be in steps.
    pub fn taking_back(self) -> Self {
        Self {
            takes_back: true,
            ..self
        }
    }
    pub const fn takes_back(&self) -> bool {
        self.takes_back
    }
    /// The same layers in parts, each for a draft of its own. A layer that expects facts is the
    /// last one of its part, so the next draft starts without them. Empty if every fact is a
    /// result.
    pub fn drafts(&self) -> Vec<Self> {
        if !self.takes_back {
            return Vec::new();
        }
        let expects = |layer: &Layer<_>| {
            matches!(
                layer,
                Layer::InSteps {
                    expected: Some(_),
                    ..
                }
            )
        };
        let parts = self.layers.split_inclusive(expects);
        let part = |layers: &[_]| Self {
            layers: layers.to_vec(),
            whole: self.whole.clone(),
            takes_back: self.takes_back,
        };
        parts.map(part).collect()
    }
    pub fn layers(&self) -> &[Layer<Arc<RuleProgram>>] {
        &self.layers
    }
    /// The rules and facts of all layers, to look at and not to run.
    pub const fn whole(&self) -> &Arc<RuleProgram> {
        &self.whole
    }
}
impl From<Arc<RuleProgram>> for LayeredProgram {
    fn from(program: Arc<RuleProgram>) -> Self {
        Self {
            layers: vec![Layer::Together(program.clone())],
            whole: program,
            takes_back: false,
        }
    }
}

impl RuleProgram {
    /// One step with the rules of some programs, that all read the same facts.
    ///
    /// Its strata are for the relations of the program only. The rules that conclude facts come
    /// after all of these, so no rule reads what another one concludes. Those that read a
    /// `GROUP` are apart, since they have to start over each time; see [`Self::starts_over`].
    pub(crate) fn step(programs: &[Self]) -> Self {
        let mut step = Self::default();
        let mut numbering = Numbering::of(&mut step);
        // bounded: the rules of one finite rule set, as all lists here.
        let mut defining: Vec<Vec<Rule<usize>>> = Vec::new();
        let mut concluding = Vec::new();
        for program in programs {
            let parts = numbering.take_in(program);
            step.facts.extend(parts.facts);
            for (place, rules) in parts.strata.into_iter().enumerate() {
                if place == defining.len() {
                    defining.push(Vec::new());
                }
                for rule in rules {
                    match rule.defines() {
                        Some(_) => defining[place].push(rule),
                        None => concluding.push(rule),
                    }
                }
            }
        }
        numbering.give_to(&mut step);
        for rules in defining.into_iter().chain([concluding]) {
            let (mut over, mut on): (Vec<_>, Vec<_>) = rules
                .into_iter()
                .partition(|rule| step.is_about_groups(rule));
            // The rules of paths read what others of the same stratum find, and so do those for
            // what a `NOT` has inside. No rule reads the result of the latter but to negate it,
            // which it does in a later stratum. So there is nothing else to move.
            debug_assert!(
                !over.iter().chain(&on).any(Rule::reads_own),
                "a NOT was read"
            );
            let is_path = |relation| matches!(relation, Relation::Path(_));
            let follows = |rule: &Rule<usize>| {
                let mut premises = rule.premises.iter();
                is_path(rule.head.relation) || premises.any(|premise| is_path(premise.relation))
            };
            if over.iter().any(|rule| is_path(rule.head.relation)) {
                let (paths, others) = on.into_iter().partition(follows);
                over = [paths, over].concat();
                on = others;
            }
            let parts = [on, over].into_iter().filter(|rules| !rules.is_empty());
            step.strata.extend(parts);
        }
        step
    }
    /// For each stratum of a step, whether its rules have to read everything each time. The
    /// groups are other ones when there are new facts, and what followed from the old ones is no
    /// longer a match. All other matches stay, so it is enough to look for new ones.
    pub(in crate::reasoning) fn starts_over(&self) -> impl Iterator<Item = bool> + '_ {
        let strata = self.strata.iter();
        strata.map(|rules| rules.iter().any(|rule| self.is_about_groups(rule)))
    }
    fn is_about_groups(&self, rule: &Rule<usize>) -> bool {
        let mut premises = rule.premises.iter();
        let is_group = |relation| matches!(relation, Relation::Group(place) if self.relations.is_replaced(place));
        rule.grouping.is_some() || premises.any(|premise| is_group(premise.relation))
    }
}
impl<T> Rule<T> {
    /// Whether a premise that has to match is what a `NOT` has inside. The compiler accepts none.
    fn reads_own(&self) -> bool {
        let mut premises = self.premises.iter();
        premises.any(|premise| matches!(premise.relation, Relation::Own(_)))
    }
}
