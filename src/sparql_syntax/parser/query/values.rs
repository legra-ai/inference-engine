use super::super::{Parser, expressions::Built};
use crate::sparql_syntax::query::{Aggregate, AggregateKind, Computed, ComputedKind, Value};
use crate::sparql_syntax::token::{Punctuation, Token};
use crate::sparql_syntax::{
    Expression, Position, SyntaxError, SyntaxErrorReason, UnaryOperator, Variable,
};
use std::mem;

/// What the expression that is read now has besides functions of values.
#[derive(Debug)]
pub(in crate::sparql_syntax::parser) struct Reading {
    computed: Vec<Computed>,
    aggregates: bool,
}

impl Parser<'_> {
    /// An expression of a query, with `EXISTS` and possibly aggregates in it.
    pub(super) fn value(
        &mut self,
        aggregates: bool,
        read: impl FnOnce(&mut Self) -> Result<Expression, SyntaxError>,
    ) -> Result<Value, SyntaxError> {
        let reading = Reading {
            computed: Vec::new(),
            aggregates,
        };
        let outer = self.reading.replace(reading);
        let expression = read(self);
        let reading = mem::replace(&mut self.reading, outer);
        Ok(Value {
            expression: expression?,
            computed: reading.map_or_else(Vec::new, |reading| reading.computed),
        })
    }
    /// `EXISTS { }`, `NOT EXISTS { }` or an aggregate, if one starts here.
    pub(in crate::sparql_syntax::parser) fn computed(
        &mut self,
    ) -> Result<Option<Built>, SyntaxError> {
        if self.reading.is_none() {
            return Ok(None);
        }
        let position = self.position();
        if self.accept_word("NOT")? {
            self.expect_word("EXISTS")?;
            let operand = Box::new(self.exists(position)?);
            let operator = UnaryOperator::Not;
            return self
                .build(Expression::Unary { operator, operand }, 1)
                .map(Some);
        }
        if self.accept_word("EXISTS")? {
            let exists = self.exists(position)?;
            return self.build(exists, 0).map(Some);
        }
        let Some(kind) = self.aggregate_kind() else {
            return Ok(None);
        };
        if !self.reading.as_ref().is_some_and(|now| now.aggregates) {
            return Err(self.error(SyntaxErrorReason::MisplacedAggregate));
        }
        self.take()?;
        let aggregate = self.nested(|parser| parser.aggregate(kind))?;
        let kind = ComputedKind::Aggregate(aggregate);
        let variable = self.stand_in(position, kind);
        self.build(variable, 0).map(Some)
    }
    fn exists(&mut self, position: Position) -> Result<Expression, SyntaxError> {
        // An aggregate cannot stand in the group, but one can stand after it.
        let outer = self.reading.take();
        let group = self.group();
        self.reading = outer;
        Ok(self.stand_in(position, ComputedKind::Exists(group?)))
    }
    fn stand_in(&mut self, position: Position, kind: ComputedKind) -> Expression {
        self.stand_ins += 1;
        // A name that no text can have, since it has a space.
        let variable = Variable::new(format!(" {}", self.stand_ins));
        if let Some(reading) = &mut self.reading {
            reading.computed.push(Computed {
                position,
                variable: variable.clone(),
                kind,
            });
        }
        Expression::Variable(variable)
    }
    fn aggregate_kind(&self) -> Option<AggregateKind> {
        let Token::Word(word) = &self.token else {
            return None;
        };
        Some(match word.to_ascii_uppercase().as_str() {
            "COUNT" => AggregateKind::Count,
            "SUM" => AggregateKind::Sum,
            "MIN" => AggregateKind::Min,
            "MAX" => AggregateKind::Max,
            "AVG" => AggregateKind::Avg,
            "SAMPLE" => AggregateKind::Sample,
            "GROUP_CONCAT" => AggregateKind::GroupConcat {
                separator: " ".to_owned(),
            },
            _ => return None,
        })
    }
    /// The arguments with their parentheses.
    fn aggregate(&mut self, mut kind: AggregateKind) -> Result<Aggregate, SyntaxError> {
        self.expect(Punctuation::OpenParenthesis)?;
        let distinct = self.accept_word("DISTINCT")?;
        let argument = if kind == AggregateKind::Count && self.accept(Punctuation::Star)? {
            None
        } else {
            Some(Box::new(self.value(false, Self::expression)?))
        };
        if let AggregateKind::GroupConcat { separator } = &mut kind
            && self.accept(Punctuation::Semicolon)?
        {
            self.expect_word("SEPARATOR")?;
            self.expect(Punctuation::Equal)?;
            let Token::String { value, .. } = &mut self.token else {
                return Err(self.unexpected("a string"));
            };
            *separator = mem::take(value);
            self.take()?;
        }
        self.expect(Punctuation::CloseParenthesis)?;
        Ok(Aggregate {
            kind,
            distinct,
            argument,
        })
    }
}
