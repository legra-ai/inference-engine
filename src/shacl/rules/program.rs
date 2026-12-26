use super::reader::RulesReader;
use crate::{
    reasoning::{Layer, LayeredProgram, RuleProgram},
    shacl::{Conditions, ShapeError, ShapeName, ShapesGraph},
    sparql_rl::RuleLimits,
};

use iri_rfc3987::Iri;

/// What somebody reads the rules for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Purpose {
    /// To infer: all rules, unless `sh:entailment` names some.
    Inference,
    /// To validate: only what `sh:entailment` asks for.
    Validation,
}

/// The rules that run, compiled.
#[derive(Clone, Debug)]
pub(crate) struct InferenceRules {
    /// How many rules of the shapes graph they are.
    pub rules: usize,
    /// The program of each layer, in order.
    pub program: LayeredProgram,
    /// The rule of the shapes graph for each rule of the program, if this has a `NOT` that can
    /// go wrong. Otherwise empty.
    // bounded: `RuleLimits::rules`.
    pub names: Vec<ShapeName>,
    /// Each class with one above it, as the shapes graph has them.
    // bounded: by the statements of the shapes graph.
    pub hierarchy: Vec<[Iri<String>; 2]>,
    /// What the target nodes of some rules have to conform to.
    pub conditions: Option<Conditions>,
}
impl InferenceRules {
    /// Find the rules of a shapes graph. `None` if none has to run.
    ///
    /// # Errors
    /// The first rule that cannot run, and why. Then none does, as a part of the conclusions
    /// could be taken for all.
    pub fn read(
        graph: &ShapesGraph,
        purpose: Purpose,
        limits: &RuleLimits,
    ) -> Result<Option<Self>, ShapeError> {
        RulesReader::new(graph, limits).read(purpose)
    }
    pub(super) fn new(
        graph: &ShapesGraph,
        rules: usize,
        layers: &[Layer<RuleProgram>],
        names: Vec<ShapeName>,
        conditions: Option<Conditions>,
    ) -> Self {
        Self {
            hierarchy: graph.hierarchy(),
            rules,
            names,
            conditions,
            program: LayeredProgram::new(layers),
        }
    }
}
