//! Programs that run one after the other.
use super::RuleProgram;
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
    layers: Vec<Arc<RuleProgram>>,
    /// Everything that the layers mention.
    whole: Arc<RuleProgram>,
}
impl LayeredProgram {
    /// Number the constants and the relations of all layers together.
    pub fn new(layers: &[RuleProgram]) -> Self {
        if let [layer] = layers {
            return Arc::new(layer.clone()).into();
        }
        let (layers, whole) = RuleProgram::numbered_together(layers);
        Self {
            layers: layers.into_iter().map(Arc::new).collect(),
            whole: Arc::new(whole),
        }
    }
    pub fn layers(&self) -> &[Arc<RuleProgram>] {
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
            layers: vec![program.clone()],
            whole: program,
        }
    }
}
