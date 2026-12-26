//! Programs that run one after the other.
use super::{Relation, Rule, RuleProgram};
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
        /// The steps that are made one time, before the others.
        // bounded: the rules of one finite rule set, as `repeated`.
        once: Vec<P>,
        /// Those that are made again, in this order, until none concludes anything new.
        repeated: Vec<P>,
    },
}
impl<P> Layer<P> {
    pub fn programs(&self) -> impl Iterator<Item = &P> {
        let (first, second) = match self {
            Self::Together(program) => (std::slice::from_ref(program), &[][..]),
            Self::InSteps { once, repeated } => (once.as_slice(), repeated.as_slice()),
        };
        first.iter().chain(second)
    }
    fn map<Q>(&self, mut change: impl FnMut(&P) -> Q) -> Layer<Q> {
        match self {
            Self::Together(program) => Layer::Together(change(program)),
            Self::InSteps { once, repeated } => Layer::InSteps {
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
        }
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
        // bounded: the rules of one finite rule set, as all lists here.
        let mut defining: Vec<Vec<Rule<usize>>> = Vec::new();
        let mut concluding = Vec::new();
        for program in programs {
            let parts = step.take_in(program);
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
        for rules in defining.into_iter().chain([concluding]) {
            let (over, on): (Vec<_>, Vec<_>) = rules
                .into_iter()
                .partition(|rule| step.is_about_groups(rule));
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
        let is_group =
            |relation| matches!(relation, Relation::Group(place) if self.relations.is_group(place));
        rule.grouping.is_some() || premises.any(|premise| is_group(premise.relation))
    }
}
