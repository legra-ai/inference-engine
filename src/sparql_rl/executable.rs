use super::{CheckedRuleSet, LoweringError, Position, RuleLabel, RuleLimits};
use crate::reasoning::{ProgramError, RuleProgram, RuleReference};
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
    ///
    /// The engine leaves out what RDF does not allow, such as a conclusion with a literal as
    /// subject. A store of your own is given such conclusions, and must not keep them.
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
    /// A rule without a translation, or one that the engine does not accept. Nothing is left
    /// out.
    pub fn executable(&self, limits: &RuleLimits) -> Result<ExecutableRuleSet, ExecutionError> {
        let rules = self.rule_set();
        let lowered = self.lower(limits)?;
        // bounded: `RuleLimits::rules`.
        let labels: Vec<_> = rules.labels().collect();
        let mut program = RuleProgram::default();
        for layer in lowered.layers() {
            // What a rule that runs once reads is complete before its layer starts, and
            // each match is found one time only. So no rule needs to be stopped.
            for rules in [&layer.once, &layer.repeated] {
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
/// Why the engine cannot run a checked rule set.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[non_exhaustive]
pub enum ExecutionError {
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
impl ExecutionError {
    /// Where in the text it is, if it is about one place.
    #[must_use]
    pub fn position(&self) -> Option<Position> {
        match self {
            Self::Lowering(error) => Some(error.position),
            Self::Program { rule, .. } => rule.as_ref().map(|rule| rule.position),
        }
    }
}
impl From<LoweringError> for ExecutionError {
    fn from(error: LoweringError) -> Self {
        Self::Lowering(error)
    }
}
impl fmt::Display for ExecutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
            Self::Lowering(error) => Some(error),
            Self::Program { error, .. } => Some(error.as_ref()),
        }
    }
}
