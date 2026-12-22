use super::Parser;
use crate::sparql_syntax::token::{Punctuation, Sign, Token};
use crate::sparql_syntax::{BinaryOperator, Expression, SyntaxError, UnaryOperator};

/// An expression and how deep its tree is. A long sum makes a deep tree without any
/// nesting in the text, so counting parentheses is not enough.
pub(super) struct Built {
    pub expression: Expression,
    pub height: usize,
}

impl Parser<'_> {
    /// An expression, wherever the grammar has one.
    pub fn expression(&mut self) -> Result<Expression, SyntaxError> {
        self.built_expression().map(|built| built.expression)
    }
    /// Put an expression over parts of this height.
    pub(super) fn build(&self, expression: Expression, parts: usize) -> Result<Built, SyntaxError> {
        let height = parts + 1;
        self.check_height(height)?;
        Ok(Built { expression, height })
    }
    fn binary(
        &self,
        operator: BinaryOperator,
        left: Built,
        right: Built,
    ) -> Result<Built, SyntaxError> {
        let parts = left.height.max(right.height);
        let expression = Expression::Binary {
            operator,
            left: Box::new(left.expression),
            right: Box::new(right.expression),
        };
        self.build(expression, parts)
    }
    pub(super) fn built_expression(&mut self) -> Result<Built, SyntaxError> {
        self.list(Punctuation::Or, Expression::Or, |parser| {
            parser.list(Punctuation::And, Expression::And, Self::relation)
        })
    }
    /// One part, or several with an operator between them.
    fn list(
        &mut self,
        operator: Punctuation,
        combine: impl FnOnce(Vec<Expression>) -> Expression,
        mut part: impl FnMut(&mut Self) -> Result<Built, SyntaxError>,
    ) -> Result<Built, SyntaxError> {
        let first = part(self)?;
        if !self.at(operator) {
            return Ok(first);
        }
        let mut height = first.height;
        // bounded: the operands in a text of limited length.
        let mut parts = vec![first.expression];
        while self.accept(operator)? {
            let next = part(self)?;
            height = height.max(next.height);
            parts.push(next.expression);
        }
        self.build(combine(parts), height)
    }
    fn relation(&mut self) -> Result<Built, SyntaxError> {
        let left = self.sum()?;
        let operator = match self.token {
            Token::Punctuation(Punctuation::Equal) => BinaryOperator::Equal,
            Token::Punctuation(Punctuation::NotEqual) => BinaryOperator::NotEqual,
            Token::Punctuation(Punctuation::Less) => BinaryOperator::Less,
            Token::Punctuation(Punctuation::LessOrEqual) => BinaryOperator::LessOrEqual,
            Token::Punctuation(Punctuation::Greater) => BinaryOperator::Greater,
            Token::Punctuation(Punctuation::GreaterOrEqual) => BinaryOperator::GreaterOrEqual,
            _ => return self.membership(left),
        };
        self.take()?;
        let right = self.sum()?;
        self.binary(operator, left, right)
    }
    fn membership(&mut self, value: Built) -> Result<Built, SyntaxError> {
        let negated = self.accept_word("NOT")?;
        if negated {
            self.expect_word("IN")?;
        } else if !self.accept_word("IN")? {
            return Ok(value);
        }
        let (candidates, height) = self.expressions()?;
        let expression = Expression::In {
            value: Box::new(value.expression),
            negated,
            candidates,
        };
        self.build(expression, height.max(value.height))
    }
    fn sum(&mut self) -> Result<Built, SyntaxError> {
        let mut left = self.product()?;
        loop {
            let position = self.position();
            let (operator, right) = match &self.token {
                Token::Punctuation(Punctuation::Plus) => {
                    self.take()?;
                    (BinaryOperator::Add, self.product()?)
                }
                Token::Punctuation(Punctuation::Minus) => {
                    self.take()?;
                    (BinaryOperator::Subtract, self.product()?)
                }
                // In `?x -1` the sign belongs to the number, but is the operator.
                Token::Number {
                    sign: Some(sign),
                    form,
                    digits,
                } => {
                    let operator = match sign {
                        Sign::Plus => BinaryOperator::Add,
                        Sign::Minus => BinaryOperator::Subtract,
                    };
                    let number = Self::number_literal(position, None, *form, digits)?;
                    self.take()?;
                    let number = self.build(Expression::Literal(number), 0)?;
                    (operator, self.product_from(number)?)
                }
                _ => return Ok(left),
            };
            left = self.binary(operator, left, right)?;
        }
    }
    fn product(&mut self) -> Result<Built, SyntaxError> {
        let first = self.unary()?;
        self.product_from(first)
    }
    fn product_from(&mut self, mut left: Built) -> Result<Built, SyntaxError> {
        loop {
            let operator = if self.accept(Punctuation::Star)? {
                BinaryOperator::Multiply
            } else if self.accept(Punctuation::Slash)? {
                BinaryOperator::Divide
            } else {
                return Ok(left);
            };
            let right = self.unary()?;
            left = self.binary(operator, left, right)?;
        }
    }
    fn unary(&mut self) -> Result<Built, SyntaxError> {
        let operator = if self.accept(Punctuation::Not)? {
            UnaryOperator::Not
        } else if self.accept(Punctuation::Plus)? {
            UnaryOperator::Plus
        } else if self.accept(Punctuation::Minus)? {
            UnaryOperator::Minus
        } else {
            return self.primary();
        };
        let operand = self.primary()?;
        let expression = Expression::Unary {
            operator,
            operand: Box::new(operand.expression),
        };
        self.build(expression, operand.height)
    }
    fn primary(&mut self) -> Result<Built, SyntaxError> {
        if self.at(Punctuation::OpenParenthesis) {
            return self.parenthesized();
        }
        if self.at_iri() {
            let name = self.iri()?;
            if self.at(Punctuation::OpenParenthesis) {
                return self.function(name);
            }
            return self.build(Expression::Iri(name), 0);
        }
        let expression = if self.at_variable() {
            Expression::Variable(self.variable()?)
        } else if self.at_literal() {
            Expression::Literal(self.literal()?)
        } else if self.at(Punctuation::OpenTripleTerm) {
            Expression::Triple(Box::new(self.expression_triple()?))
        } else if matches!(self.token, Token::Word(_)) {
            return self.built_in();
        } else {
            return Err(self.unexpected("an expression"));
        };
        self.build(expression, 0)
    }
}
