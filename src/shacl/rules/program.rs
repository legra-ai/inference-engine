use super::{
    checks::KnownCheck, endless::Endless, evaluated::RuleQuery, reader::RulesReader, unmade::Unmade,
};
use crate::{
    reasoning::LayeredProgram,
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
    /// What runs in place of it if the data has the IRI `sh:tempTriple`. `None` if that makes no
    /// difference.
    pub if_temporary: Option<LayeredProgram>,
    /// The checks of node expressions, by their numbers.
    // bounded: `RuleLimits::rules`.
    pub checks: Vec<KnownCheck>,
    /// The rule of the shapes graph for each rule of the program, if this has a `NOT` that can
    /// go wrong. Otherwise empty.
    // bounded: `RuleLimits::rules`.
    pub names: Vec<ShapeName>,
    /// Each class with one above it, as the shapes graph has them.
    // bounded: by the statements of the shapes graph.
    pub hierarchy: Vec<[Iri<String>; 2]>,
    /// What the target nodes of some rules have to conform to.
    pub conditions: Option<Conditions>,
    /// The queries that no rule can say, by their numbers.
    // bounded: the rules of the shapes graph.
    pub queries: Vec<RuleQuery>,
    /// What their templates name in vain.
    // bounded: written out in the queries.
    pub unmade: Vec<Unmade>,
    /// Which of the rules may go on for ever.
    // bounded: the rules of the shapes graph.
    pub endless: Vec<Endless>,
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
    /// Only the program, without what else belongs to it.
    pub(super) const fn new(program: LayeredProgram, names: Vec<ShapeName>) -> Self {
        Self {
            rules: 0,
            program,
            if_temporary: None,
            checks: Vec::new(),
            names,
            hierarchy: Vec::new(),
            conditions: None,
            queries: Vec::new(),
            unmade: Vec::new(),
            endless: Vec::new(),
        }
    }
}
