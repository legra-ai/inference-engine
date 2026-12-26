use super::parser::RuleParser;
use super::well_formed::WellFormedness;
use super::{
    CheckError, CheckedRuleSet, DependencyGraph, ParseError, Rule, RuleLabel, RuleLimits,
    WellFormednessError,
};
use crate::sparql_syntax::{ParseOptions, Position, TriplePattern};
use iri_rfc3987::Iri;
use serde::Serialize;

/// A rule set as its text says it, with shorthand and paths written out as triples.
/// Only a parser makes one, so its size and nesting are within limits.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RuleSet {
    // bounded: written out in a text of limited length.
    pub(super) versions: Vec<String>,
    // bounded: written out in a text of limited length.
    pub(super) imports: Vec<Import>,
    // bounded: written out in a text of limited length.
    pub(super) data: Vec<DataBlock>,
    // bounded: `RuleLimits::rules`.
    pub(super) rules: Vec<Rule>,
}

/// `IMPORTS <...>`
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Import {
    /// Where it stands in the text.
    pub position: Position,
    /// The rule set to import.
    pub iri: Iri<String>,
}

/// `DATA { ... }`. A label names the same blank node in all blocks of a rule set.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DataBlock {
    /// Where it starts in the text.
    pub position: Position,
    /// Triples without variables.
    // bounded: written out in a text of limited length.
    pub triples: Vec<TriplePattern>,
}

impl RuleSet {
    /// Rules that come from queries.
    #[cfg(feature = "engine")]
    pub(crate) fn of(rules: Vec<Rule>) -> Self {
        Self {
            rules,
            ..Self::default()
        }
    }
    /// Read a text. This checks only the grammar.
    ///
    /// # Errors
    /// The first place where the text does not follow the grammar or exceeds a limit.
    pub fn parse(
        text: &str,
        options: &ParseOptions,
        limits: &RuleLimits,
    ) -> Result<Self, ParseError> {
        RuleParser::new(text, options, limits)?.rule_set()
    }
    /// The `VERSION` declarations. They are hints and change nothing.
    #[must_use]
    pub fn versions(&self) -> &[String] {
        &self.versions
    }
    /// Other rule sets that belong to this one.
    #[must_use]
    pub fn imports(&self) -> &[Import] {
        &self.imports
    }
    /// How many triples the `DATA` blocks state.
    #[must_use]
    pub fn data_triples(&self) -> usize {
        self.data.iter().map(|block| block.triples.len()).sum()
    }
    /// Which rules there are, in the order of the text. A
    /// `RuleIndex` counts them from zero.
    pub fn labels(&self) -> impl ExactSizeIterator<Item = RuleLabel> + '_ {
        let rules = self.rules.iter().enumerate();
        rules.map(|(index, rule)| rule.label(index))
    }
    pub(super) fn data(&self) -> &[DataBlock] {
        &self.data
    }
    pub(super) fn rules(&self) -> &[Rule] {
        &self.rules
    }
    /// Check that every rule is well-formed: each variable has a value before it is
    /// used and none is given a second one.
    ///
    /// # Errors
    /// The first rule that is not, and why.
    pub fn check_well_formed(&self) -> Result<(), WellFormednessError> {
        let mut rules = self.rules.iter().enumerate();
        rules.try_for_each(|(index, rule)| WellFormedness::check(index, rule))
    }
    /// Check everything that has to hold before the rules can run, and order them.
    ///
    /// # Errors
    /// An import, since these are not supported yet; a rule that is not well-formed;
    /// rules that cannot be ordered; or a limit that is exceeded.
    pub fn check(self, limits: &RuleLimits) -> Result<CheckedRuleSet, CheckError> {
        if let Some(import) = self.imports.first() {
            return Err(CheckError::Import(import.clone()));
        }
        self.check_well_formed()?;
        let dependencies = DependencyGraph::new(&self.rules, limits)?;
        let layers = dependencies.layers(&self.rules)?;
        Ok(CheckedRuleSet::new(self, dependencies, layers))
    }
}
