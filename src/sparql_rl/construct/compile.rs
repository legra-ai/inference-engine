//! Compiles rules one by one, for steps or for a common fixpoint.
use super::{BoundValue, ConstructError};
use crate::reasoning::{Focus, RuleProgram};
use crate::sparql_rl::{
    Element, ExecutionError, MatchedGraph, Negation, Rule, RuleLimits, Target,
    lowering::{Atoms, Lowering},
    well_formed::WellFormedness,
};
use crate::sparql_syntax::Variable;
use datalog_structural_model::{ConstantSymbol, RuleIndex, Term};
use std::collections::HashSet;

impl Rule {
    /// The program of this rule alone. `index` tells it from others that run with it.
    ///
    /// # Errors
    /// The rule is not well-formed, or the engine cannot run it.
    pub(crate) fn compile(
        &self,
        index: usize,
        origin: &Origin,
        limits: &RuleLimits,
    ) -> Result<RuleProgram, ConstructError> {
        WellFormedness::check(index, self)?;
        let lowered = Lowering::alone(index, self, limits).map_err(ExecutionError::from)?;
        let owner = RuleIndex::new(origin.owner);
        let focus = origin.focus.focus();
        let program = RuleProgram::for_focus(lowered.program(), owner, focus.as_ref());
        Ok(program.map_err(|error| ExecutionError::Program {
            rule: Some(Box::new(self.label(index))),
            error: Box::new(error),
        })?)
    }
    /// Whether what it infers can depend on when it runs, compared to other rules.
    ///
    /// A new blank node is no reason, since each solution has one of its own, however often the
    /// rule runs.
    pub(crate) fn depends_on_order(&self) -> bool {
        // Without a target, a rule about the base graph always has the same result.
        let mut has_target = false;
        // bounded: variables that one rule names.
        let mut given = HashSet::new();
        self.body.iter().any(|part| {
            let is_base = self.graph == MatchedGraph::Base;
            let is_same = is_base && !has_target;
            match &part.element {
                Element::Triple(pattern) => {
                    pattern.visit_variables(&mut |variable| {
                        given.insert(variable);
                    });
                    false
                }
                Element::Path(path) => {
                    path.pattern.visit_variables(&mut |variable| {
                        given.insert(variable);
                    });
                    false
                }
                Element::Target(target) => {
                    has_target = true;
                    target.pattern.visit_variables(&mut |variable| {
                        given.insert(variable);
                    });
                    false
                }
                // A node can conform before a fact comes and not after it, and the other way round.
                Element::Conforming(_) => true,
                // The query can have anything.
                Element::Constructed(_) => true,
                Element::Filter(_) => false,
                Element::Set(set) => {
                    given.insert(&set.variable);
                    false
                }
                Element::Not(negation) => {
                    let is_of_base = is_base || negation.graph == MatchedGraph::Base;
                    !(is_same || is_of_base && !negation.reads(&given))
                }
                Element::Group(_) | Element::Combined(_) => !is_same,
            }
        })
    }
}
/// Which of the rules of somebody a rule stands for.
#[derive(Clone, Debug)]
pub(crate) struct Origin {
    /// The number of the first rule that stands for the same one. They make the same new terms.
    pub owner: usize,
    pub focus: RuleFocus,
}
/// What a rule runs for.
#[derive(Clone, Debug)]
pub(crate) enum RuleFocus {
    /// The graph.
    Graph,
    Node(BoundValue),
    /// The nodes that a [`Target`] of the rule gives.
    Target,
}
impl RuleFocus {
    fn focus(&self) -> Option<Focus> {
        let node = match self {
            Self::Graph => return None,
            Self::Node(BoundValue::Iri(iri)) => Term::Constant(ConstantSymbol::new(iri.as_str())),
            Self::Node(BoundValue::Literal(literal)) => Atoms::literal(literal),
            Self::Target => Term::Variable((&Target::node()).into()),
        };
        let way = (&Target::way()).into();
        Some(Focus { node, way })
    }
}
impl Negation {
    /// Whether one of its filters needs a value from outside, or a path starts there. The engine
    /// then looks for the absence of each solution so far, and later ones are not among them.
    fn reads(&self, given: &HashSet<&Variable>) -> bool {
        // bounded: variables that one rule names.
        let mut matched = HashSet::new();
        for part in &self.body {
            if let Element::Triple(pattern) = &part.element {
                pattern.visit_variables(&mut |variable| {
                    matched.insert(variable);
                });
            }
            if let Element::Path(path) = &part.element {
                path.pattern.visit_variables(&mut |variable| {
                    matched.insert(variable);
                });
            }
        }
        let mut reads = false;
        for part in &self.body {
            if let Element::Path(path) = &part.element {
                path.pattern
                    .visit_variables(&mut |variable| reads |= given.contains(variable));
            }
            if let Element::Filter(condition) = &part.element {
                condition.visit_variables(&mut |variable| {
                    reads |= given.contains(variable) && !matched.contains(variable);
                });
            }
        }
        reads
    }
}
