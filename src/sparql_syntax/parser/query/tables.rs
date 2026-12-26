use super::super::Parser;
use crate::sparql_syntax::query::Table;
use crate::sparql_syntax::token::Punctuation;
use crate::sparql_syntax::{SyntaxError, SyntaxErrorReason, TermPattern, TriplesForm};

impl Parser<'_> {
    /// What stands after `VALUES`.
    pub(super) fn table(&mut self) -> Result<Table, SyntaxError> {
        let position = self.position();
        let mut variables = Vec::new();
        let is_short = self.at_variable();
        if is_short {
            variables.push(self.variable()?);
        } else {
            self.expect(Punctuation::OpenParenthesis)?;
            while !self.accept(Punctuation::CloseParenthesis)? {
                let variable = self.variable()?;
                if variables.contains(&variable) {
                    let reason = SyntaxErrorReason::AssignedTwice(variable.to_string());
                    return Err(SyntaxError::new(position, reason));
                }
                variables.push(variable);
            }
        }
        self.expect(Punctuation::OpenBrace)?;
        let mut rows = Vec::new();
        while !self.accept(Punctuation::CloseBrace)? {
            let start = self.position();
            let mut row = Vec::with_capacity(variables.len());
            if is_short {
                row.push(self.table_term()?);
            } else {
                self.expect(Punctuation::OpenParenthesis)?;
                while !self.accept(Punctuation::CloseParenthesis)? {
                    row.push(self.table_term()?);
                }
            }
            if row.len() != variables.len() {
                let reason = SyntaxErrorReason::RowLength {
                    expected: variables.len(),
                    found: row.len(),
                };
                return Err(SyntaxError::new(start, reason));
            }
            rows.push(row);
        }
        Ok(Table {
            position,
            variables,
            rows,
        })
    }
    fn table_term(&mut self) -> Result<Option<TermPattern>, SyntaxError> {
        const EXPECTED: &str = "an IRI, a literal, a triple term or UNDEF";
        if self.accept_word("UNDEF")? {
            return Ok(None);
        }
        let refusal = self.unexpected(EXPECTED);
        let term = match self.at(Punctuation::OpenTripleTerm) {
            true => self.triple_term(TriplesForm::Data)?,
            false => self.plain_term(TriplesForm::Data, EXPECTED)?,
        };
        let mut is_data = true;
        term.visit(&mut |part| {
            is_data &= match part {
                TermPattern::BlankNode(_) => false,
                // Only an IRI can be the subject here, as in the grammar.
                TermPattern::Triple(triple) => matches!(triple.subject, TermPattern::Iri(_)),
                _ => true,
            };
        });
        if !is_data {
            return Err(refusal);
        }
        Ok(Some(term))
    }
}
