use super::{
    CheckedRuleSet, Element, LoweringError, MatchedGraph, Rule, RuleElement, RuleLabel, RuleLimits,
};
use crate::reasoning::{ProgramError, RuleProgram, RuleReference};
use crate::sparql_syntax::{Position, TermPattern};
use serde::Serialize;
use std::{error::Error, fmt, sync::Arc};

/// A rule set that the engine can run. Only [`CheckedRuleSet::executable`] makes one.
#[derive(Clone, Debug)]
pub struct ExecutableRuleSet {
    program: Arc<RuleProgram>,
    // bounded: `RuleLimits::rules`.
    labels: Vec<RuleLabel>,
}
impl ExecutableRuleSet {
    /// The program for an executor. The triples of the `DATA` blocks are facts of it.
    #[must_use]
    pub const fn program(&self) -> &Arc<RuleProgram> {
        &self.program
    }
    /// Which rule of the text a proof names. `None` for a fact of a `DATA` block, and for
    /// a rule of another program.
    #[must_use]
    pub fn rule(&self, reference: RuleReference) -> Option<&RuleLabel> {
        match reference {
            RuleReference::Program(index) => self.labels.get(index.get()),
            _ => None,
        }
    }
}

impl CheckedRuleSet {
    /// Compile the rules for the engine.
    ///
    /// # Errors
    /// The first part of a rule that the engine cannot run yet. Nothing is left out.
    pub fn executable(&self, limits: &RuleLimits) -> Result<ExecutableRuleSet, ExecutionError> {
        let rules = self.rule_set();
        for (index, rule) in rules.rules().iter().enumerate() {
            if let Some((position, construct)) = rule.unsupported() {
                return Err(ExecutionError::Unsupported {
                    position,
                    rule: Box::new(rule.label(index)),
                    construct,
                });
            }
        }
        let lowered = self.lower(limits)?;
        // bounded: `RuleLimits::rules`.
        let labels: Vec<_> = rules.labels().collect();
        let mut program = RuleProgram::default();
        for layer in lowered.layers() {
            // Only rules that make new terms run once, and those were refused above.
            let rules = &layer.repeated;
            let origin = |rule| rules.origin(rule).unwrap_or(rule);
            let compiled = RuleProgram::for_rules(rules.program(), origin);
            program = program.then(&compiled.map_err(|error| {
                ExecutionError::Program {
                    rule: error
                        .rule()
                        .and_then(|rule| labels.get(origin(rule).get()))
                        .map(|label| Box::new(label.clone())),
                    error: Box::new(error),
                }
            })?);
        }
        let program = program.with_data(lowered.facts());
        let program = program.map_err(|error| ExecutionError::Program {
            rule: None,
            error: Box::new(error),
        })?;
        Ok(ExecutableRuleSet {
            program: Arc::new(program),
            labels,
        })
    }
}
impl Rule {
    /// The first part that the engine cannot run yet, and where it stands.
    fn unsupported(&self) -> Option<(Position, UnsupportedConstruct)> {
        if self.graph == MatchedGraph::Base {
            return Some((self.position, UnsupportedConstruct::Ground));
        }
        let in_body = Self::unsupported_in(&self.body);
        in_body.or_else(|| Some((self.position, self.new_term()?)))
    }
    fn unsupported_in(elements: &[RuleElement]) -> Option<(Position, UnsupportedConstruct)> {
        elements.iter().find_map(|part| {
            let construct = match &part.element {
                Element::Triple(_) => return None,
                Element::Not(negation) if negation.graph == MatchedGraph::Everything => {
                    return Self::unsupported_in(&negation.body);
                }
                Element::Not(_) => UnsupportedConstruct::Ground,
                Element::Filter(_) => UnsupportedConstruct::Filter,
                Element::Set(_) => UnsupportedConstruct::Set,
                Element::Group(_) => UnsupportedConstruct::Group,
            };
            Some((part.position, construct))
        })
    }
    /// What the head makes for each solution.
    fn new_term(&self) -> Option<UnsupportedConstruct> {
        let mut found = None;
        for template in &self.head {
            for term in [&template.subject, &template.object] {
                if let TermPattern::Triple(triple) = term {
                    triple.visit_variables(&mut |_| {
                        found.get_or_insert(UnsupportedConstruct::NewTripleTerm);
                    });
                }
            }
            template.visit_blank_nodes(&mut |_| {
                found.get_or_insert(UnsupportedConstruct::NewBlankNode);
            });
        }
        found
    }
}

/// A part of the language that can be read, checked and translated, but not run yet.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub enum UnsupportedConstruct {
    /// `FILTER`
    Filter,
    /// `SET`
    Set,
    /// `GROUP`
    Group,
    /// `GROUND { ... }` around the whole body, or in a `NOT`.
    Ground,
    /// A blank node in the head, which is another one for each solution.
    NewBlankNode,
    /// A triple term in the head that has a variable in it.
    NewTripleTerm,
}
impl fmt::Display for UnsupportedConstruct {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Filter => "FILTER",
            Self::Set => "SET",
            Self::Group => "GROUP",
            Self::Ground => "GROUND",
            Self::NewBlankNode => "a blank node in the head",
            Self::NewTripleTerm => "a triple term with a variable in the head",
        })
    }
}

/// Why the engine cannot run a checked rule set.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum ExecutionError {
    /// A rule uses a part of the language that cannot run yet.
    Unsupported {
        /// Where the part starts, or the rule for something in its head.
        position: Position,
        /// The rule.
        rule: Box<RuleLabel>,
        /// What it is.
        construct: UnsupportedConstruct,
    },
    /// A rule or a data block has no translation.
    Lowering(LoweringError),
    /// The engine does not accept the translation.
    Program {
        /// The rule, unless it is about the data blocks.
        rule: Option<Box<RuleLabel>>,
        /// Why not.
        error: Box<ProgramError>,
    },
}
impl From<LoweringError> for ExecutionError {
    fn from(error: LoweringError) -> Self {
        Self::Lowering(error)
    }
}
impl fmt::Display for ExecutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported {
                position,
                rule,
                construct,
            } => write!(
                f,
                "{position}: in {rule}, {construct} is not supported yet when rules run"
            ),
            Self::Lowering(error) => error.fmt(f),
            Self::Program {
                rule: Some(rule),
                error,
            } => write!(f, "{}: in {rule}, {error}", rule.position),
            Self::Program { rule: None, error } => error.fmt(f),
        }
    }
}
impl Error for ExecutionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Unsupported { .. } => None,
            Self::Lowering(error) => Some(error),
            Self::Program { error, .. } => Some(error.as_ref()),
        }
    }
}
