use super::RuleParser;
use super::body::Sequence;
use crate::sparql_rl::{AggregateAssignment, Group, ParseError};
use crate::sparql_syntax::{Punctuation, Variable};

impl RuleParser<'_> {
    /// `GROUP BY ... { ... } [ ... ]` after its first word.
    pub(super) fn group(&mut self) -> Result<Group, ParseError> {
        let keys = if self.syntax.accept_word("BY")? {
            self.group_keys()?
        } else {
            Vec::new()
        };
        let pattern = self.sequence(Sequence::Group)?;
        self.syntax.expect(Punctuation::OpenBracket)?;
        // bounded: written out in one group.
        let mut aggregates = Vec::new();
        if !self.syntax.at(Punctuation::CloseBracket) {
            loop {
                aggregates.push(self.aggregate()?);
                if !self.syntax.accept(Punctuation::Comma)? {
                    break;
                }
            }
        }
        self.syntax.expect(Punctuation::CloseBracket)?;
        Ok(Group {
            keys,
            pattern,
            aggregates,
        })
    }
    /// The variables after `BY`. The keys are a set, so naming one twice is no error.
    fn group_keys(&mut self) -> Result<Vec<Variable>, ParseError> {
        let mut seen = std::collections::HashSet::new();
        // bounded: written out in one group.
        let mut keys = Vec::new();
        loop {
            let variable = self.syntax.variable()?;
            if seen.insert(variable.clone()) {
                keys.push(variable);
            }
            if !self.syntax.at_variable() {
                return Ok(keys);
            }
        }
    }
    fn aggregate(&mut self) -> Result<AggregateAssignment, ParseError> {
        let position = self.syntax.position();
        let variable = self.syntax.variable()?;
        self.syntax.expect(Punctuation::Assign)?;
        Ok(AggregateAssignment {
            position,
            variable,
            call: self.syntax.aggregate_call()?,
        })
    }
}
