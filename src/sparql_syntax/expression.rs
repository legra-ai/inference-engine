use super::{BuiltInFunction, TriplePattern, Variable};
use iri_rfc3987::Iri;
use rdf_structural_model::Literal;

/// Something that has a value for each solution, or an error.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Expression {
    /// The value of a variable.
    Variable(Variable),
    /// An IRI.
    Iri(Iri<String>),
    /// A literal, as written.
    Literal(Literal),
    /// A triple term, possibly with variables in it, but without blank nodes.
    Triple(Box<TriplePattern>),
    /// `a || b || ...`, at least two.
    Or(Vec<Expression>),
    /// `a && b && ...`, at least two.
    And(Vec<Expression>),
    /// An operator before its operand.
    Unary {
        /// The operator.
        operator: UnaryOperator,
        /// What it applies to.
        operand: Box<Expression>,
    },
    /// An operator between its operands.
    Binary {
        /// The operator.
        operator: BinaryOperator,
        /// The operand before it.
        left: Box<Expression>,
        /// The operand after it.
        right: Box<Expression>,
    },
    /// `value IN (...)` or `value NOT IN (...)`.
    In {
        /// What is looked for.
        value: Box<Expression>,
        /// Whether it is `NOT IN`.
        negated: bool,
        /// Where it is looked for. Can be empty.
        candidates: Vec<Expression>,
    },
    /// A function with a keyword.
    BuiltIn(BuiltInCall),
    /// A function named by an IRI, among these the casts to XSD datatypes.
    Function {
        /// The function.
        name: Iri<String>,
        /// Its arguments.
        arguments: Vec<Expression>,
    },
}

/// The use of a function with a keyword.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct BuiltInCall {
    /// The function.
    pub function: BuiltInFunction,
    /// Its arguments, as many as the function takes.
    pub arguments: Vec<Expression>,
    /// For `IRI` and `URI`, the base at this place in the text.
    pub base: Option<Iri<String>>,
}

/// An operator with one operand.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum UnaryOperator {
    /// `!`
    Not,
    /// `+`
    Plus,
    /// `-`
    Minus,
}

/// An operator with two operands.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum BinaryOperator {
    /// `=`
    Equal,
    /// `!=`
    NotEqual,
    /// `<`
    Less,
    /// `<=`
    LessOrEqual,
    /// `>`
    Greater,
    /// `>=`
    GreaterOrEqual,
    /// `+`
    Add,
    /// `-`
    Subtract,
    /// `*`
    Multiply,
    /// `/`
    Divide,
}

impl Expression {
    /// Visit every variable from left to right, as often as it occurs.
    pub fn visit_variables<'a>(&'a self, visitor: &mut impl FnMut(&'a Variable)) {
        self.visit(&mut |expression| match expression {
            Self::Variable(variable) => visitor(variable),
            Self::Triple(triple) => triple.visit_variables(visitor),
            _ => {}
        });
    }
    /// Visit this expression and every one inside it, from left to right.
    pub fn visit<'a>(&'a self, visitor: &mut impl FnMut(&'a Self)) {
        visitor(self);
        match self {
            Self::Variable(_) | Self::Iri(_) | Self::Literal(_) | Self::Triple(_) => {}
            Self::Unary { operand, .. } => operand.visit(visitor),
            Self::Binary { left, right, .. } => {
                left.visit(visitor);
                right.visit(visitor);
            }
            Self::In {
                value, candidates, ..
            } => {
                value.visit(visitor);
                for candidate in candidates {
                    candidate.visit(visitor);
                }
            }
            Self::Or(parts)
            | Self::And(parts)
            | Self::BuiltIn(BuiltInCall {
                arguments: parts, ..
            })
            | Self::Function {
                arguments: parts, ..
            } => {
                for part in parts {
                    part.visit(visitor);
                }
            }
        }
    }
}
