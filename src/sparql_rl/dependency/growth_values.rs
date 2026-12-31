//! What the value of an expression is made of.
use super::growth::{Growth, Point, Scope};
use super::overlap::{Name, TooManyComparisons};
use crate::sparql_rl::{Combined, MatchedGraph};
use crate::sparql_syntax::{
    AggregateArgument, AggregateCall, AggregateFunction, BinaryOperator, BuiltInFunction,
    Expression, TermPattern, UnaryOperator, Variable,
};
use iri_rfc3987::Iri;

/// What a function can do with terms that it already made.
enum Effect {
    /// Its value is true or false.
    Test,
    /// It gives a part or another form of its argument. Of its own results it makes nothing new,
    /// or only so much.
    Form,
    /// It can go on with its own results for ever.
    New,
    /// It makes a term that belongs to the solution.
    OfSolution,
    /// One of its last two arguments.
    Choice,
}

impl<'a> Growth<'a> {
    /// The edges to a point that has the value of an expression. `is_new` if something new is made
    /// of that value.
    pub(super) fn value(
        &mut self,
        scope: &Scope<'a>,
        expression: &Expression,
        is_new: bool,
        to: Point,
    ) -> Result<(), TooManyComparisons> {
        let (parts, is_new) = match expression {
            Expression::Variable(variable) => {
                return match scope.variable(variable) {
                    Some(from) => self.edge(from, to, is_new),
                    None => Ok(()),
                };
            }
            // A triple term has its parts inside, and only terms in the same place are compared.
            Expression::Iri(_)
            | Expression::Literal(_)
            | Expression::Triple(_)
            | Expression::Or(_)
            | Expression::And(_)
            | Expression::In { .. }
            | Expression::Unary {
                operator: UnaryOperator::Not,
                ..
            } => return Ok(()),
            Expression::Unary { operand, .. } => return self.value(scope, operand, is_new, to),
            Expression::Binary {
                operator,
                left,
                right,
            } => {
                if operator.is_arithmetic() {
                    self.value(scope, left, true, to)?;
                    self.value(scope, right, true, to)?;
                }
                return Ok(());
            }
            // The functions that have an IRI are casts.
            Expression::Function { arguments, .. } => (&arguments[..], is_new),
            Expression::BuiltIn(call) => match Effect::of(call.function) {
                Effect::Test => return Ok(()),
                Effect::OfSolution => return self.of_solution(scope, &[], to),
                Effect::Form => (&call.arguments[..], is_new),
                Effect::New => (&call.arguments[..], true),
                Effect::Choice => (call.arguments.get(1..).unwrap_or_default(), is_new),
            },
        };
        for part in parts {
            self.value(scope, part, is_new, to)?;
        }
        Ok(())
    }
    /// The edges to a point that has a value for each group.
    pub(super) fn aggregate(
        &mut self,
        inner: &Scope<'a>,
        keys: &[Variable],
        call: &AggregateCall,
        to: Point,
    ) -> Result<(), TooManyComparisons> {
        let argument = match &call.argument {
            AggregateArgument::Solutions => None,
            AggregateArgument::Variable(variable) => inner.variable(variable),
        };
        let is_new = match call.function {
            AggregateFunction::Min | AggregateFunction::Max => false,
            AggregateFunction::Count if call.distinct && argument.is_some() => true,
            AggregateFunction::Count => return self.of_solution(inner, keys, to),
            AggregateFunction::Sum => {
                self.of_solution(inner, keys, to)?;
                true
            }
        };
        argument.map_or(Ok(()), |from| self.edge(from, to, is_new))
    }
    /// The smallest and the largest node are one of the nodes, and a sum can be a new number.
    pub(super) fn combined(
        &mut self,
        scope: &mut Scope<'a>,
        combined: &'a Combined,
        graph: MatchedGraph,
    ) -> Result<(), TooManyComparisons> {
        let is_new = combined.function == AggregateFunction::Sum;
        let to = self.name(scope, Name::Variable(&combined.variable));
        for source in &combined.sources {
            let inner = self.elements(&source.elements, graph)?;
            if let TermPattern::Variable(node) = &source.node
                && let Some(from) = inner.variable(node).or_else(|| scope.variable(node))
            {
                self.edge(from, to, is_new)?;
            }
        }
        Ok(())
    }
}
impl BinaryOperator {
    const fn is_arithmetic(self) -> bool {
        matches!(
            self,
            Self::Add | Self::Subtract | Self::Multiply | Self::Divide
        )
    }
}
impl Effect {
    const fn of(function: BuiltInFunction) -> Self {
        use BuiltInFunction as F;
        match function {
            F::Bound
            | F::Contains
            | F::HasLang
            | F::HasLangDir
            | F::IsBlank
            | F::IsIri
            | F::IsLiteral
            | F::IsNumeric
            | F::IsTriple
            | F::IsUri
            | F::LangMatches
            | F::Regex
            | F::SameTerm
            | F::StrEnds
            | F::StrStarts
            // As a triple term that is written out.
            | F::Triple => Self::Test,
            F::Concat
            | F::EncodeForUri
            | F::Md5
            | F::Replace
            | F::Sha1
            | F::Sha256
            | F::Sha384
            | F::Sha512 => Self::New,
            F::BNode | F::Rand | F::StrUuid | F::Uuid => Self::OfSolution,
            F::If => Self::Choice,
            // A function that is new here has to be in one of these lists.
            F::Abs
            | F::Ceil
            | F::Coalesce
            | F::Datatype
            | F::Day
            | F::Floor
            | F::Hours
            | F::Iri
            | F::Lang
            | F::LangDir
            | F::LCase
            | F::Minutes
            | F::Month
            | F::Now
            | F::Object
            | F::Predicate
            | F::Round
            | F::Seconds
            | F::Str
            | F::StrAfter
            | F::StrBefore
            | F::StrDt
            | F::StrLang
            | F::StrLangDir
            | F::StrLen
            | F::Subject
            | F::SubStr
            | F::Timezone
            | F::Tz
            | F::UCase
            | F::Uri
            | F::Year => Self::Form,
        }
    }
}
impl Expression {
    /// Whether it is true where a variable has this value. `None` if that depends on more.
    pub(super) fn holds_for(&self, variable: &Variable, value: &Iri<String>) -> Option<bool> {
        // Whether two of its parts are the variable and an IRI, and this is the value.
        let equal = |one: &Self, other: &Self| match (one, other) {
            (Self::Variable(name), Self::Iri(iri)) | (Self::Iri(iri), Self::Variable(name))
                if name == variable =>
            {
                Some(iri == value)
            }
            _ => None,
        };
        let part = |part: &Self| part.holds_for(variable, value);
        match self {
            Self::Binary {
                operator: BinaryOperator::Equal,
                left,
                right,
            } => equal(left, right),
            Self::Binary {
                operator: BinaryOperator::NotEqual,
                left,
                right,
            } => equal(left, right).map(|is_equal| !is_equal),
            Self::In {
                value: one,
                negated,
                candidates,
            } => {
                let found = candidates.iter().map(|other| equal(one, other));
                Self::any(found).map(|is_in| is_in != *negated)
            }
            Self::Unary {
                operator: UnaryOperator::Not,
                operand,
            } => part(operand).map(|holds| !holds),
            Self::Or(parts) => Self::any(parts.iter().map(part)),
            Self::And(parts) => {
                let refused = parts.iter().map(|one| part(one).map(|holds| !holds));
                Self::any(refused).map(|is_refused| !is_refused)
            }
            _ => None,
        }
    }
    /// Whether one of them is true, if that is known.
    fn any(parts: impl Iterator<Item = Option<bool>>) -> Option<bool> {
        let mut known = Some(false);
        for part in parts {
            match part {
                Some(true) => return Some(true),
                Some(false) => {}
                None => known = None,
            }
        }
        known
    }
}
