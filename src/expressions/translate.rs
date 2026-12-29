//! From the expressions of the shared Datalog model.
use super::{
    Comparison, Expression, Function,
    function::{Cast, Digest, NewTerm},
    number::Operation,
};
use datalog_structural_model::{BindExpr, BuiltinFilter, DatalogFeature, Term, TripleTermFunction};

/// Why an expression cannot be calculated.
pub(crate) enum UnsupportedExpression<E> {
    /// The engine does not have it.
    Feature(DatalogFeature),
    /// An operand has no translation.
    Operand(E),
}
/// Translates expressions, with a translation for their operands.
pub(crate) struct Translator<F>(pub F);

type Translated<T, E> = Result<Expression<T>, UnsupportedExpression<E>>;

impl<T, E, F: FnMut(&Term) -> Result<T, E>> Translator<F> {
    fn operand(&mut self, term: &Term) -> Translated<T, E> {
        let operand = (self.0)(term).map_err(UnsupportedExpression::Operand);
        operand.map(Expression::Operand)
    }
    pub fn filter(&mut self, filter: &BuiltinFilter) -> Translated<T, E> {
        self.condition(filter, &mut |this, term: &Term| this.operand(term))
    }
    /// A condition over operands that `part` translates.
    fn condition<O>(
        &mut self,
        filter: &BuiltinFilter<O>,
        part: &mut impl FnMut(&mut Self, &O) -> Translated<T, E>,
    ) -> Translated<T, E> {
        use BuiltinFilter as F;
        let mut two = |this: &mut Self, a: &O, b: &O| {
            Ok::<_, UnsupportedExpression<E>>(Box::new([part(this, a)?, part(this, b)?]))
        };
        let compare = |comparison, pair| Expression::Compare(comparison, pair);
        let test =
            |function, pair: Box<[Expression<T>; 2]>| Expression::Call(function, Vec::from(*pair));
        Ok(match filter {
            F::Eq(a, b) => compare(Comparison::Equal, two(self, a, b)?),
            F::Ne(a, b) => Expression::Not(Box::new(compare(Comparison::Equal, two(self, a, b)?))),
            F::Lt(a, b) => compare(Comparison::Less, two(self, a, b)?),
            F::Le(a, b) => compare(Comparison::LessOrEqual, two(self, a, b)?),
            F::Gt(a, b) => compare(Comparison::Greater, two(self, a, b)?),
            F::Ge(a, b) => compare(Comparison::GreaterOrEqual, two(self, a, b)?),
            F::SameTerm(a, b) => test(Function::SameTerm, two(self, a, b)?),
            F::Contains(a, b) => test(Function::Contains, two(self, a, b)?),
            F::StrStarts(a, b) => test(Function::StrStarts, two(self, a, b)?),
            F::StrEnds(a, b) => test(Function::StrEnds, two(self, a, b)?),
            F::LangMatches(a, b) => test(Function::LangMatches, two(self, a, b)?),
            F::IsIri(a) => Expression::Call(Function::IsIri, vec![part(self, a)?]),
            F::IsBlank(a) => Expression::Call(Function::IsBlank, vec![part(self, a)?]),
            F::IsLiteral(a) => Expression::Call(Function::IsLiteral, vec![part(self, a)?]),
            F::IsNumeric(a) => Expression::Call(Function::IsNumeric, vec![part(self, a)?]),
            F::IsTriple(a) => Expression::Call(Function::IsTriple, vec![part(self, a)?]),
            F::HasLang(a) => Expression::Call(Function::HasLang, vec![part(self, a)?]),
            F::HasLangDir(a) => Expression::Call(Function::HasLangDir, vec![part(self, a)?]),
            F::RegexMatch {
                value,
                pattern,
                flags,
            } => {
                let mut arguments = vec![part(self, value)?, part(self, pattern)?];
                if let Some(flags) = flags {
                    arguments.push(part(self, flags)?);
                }
                Expression::Call(Function::Regex, arguments)
            }
            F::Not(inner) => Expression::Not(Box::new(self.condition(inner, part)?)),
            F::And(a, b) => Expression::And(Box::new([
                self.condition(a, part)?,
                self.condition(b, part)?,
            ])),
            F::Or(a, b) => Expression::Or(Box::new([
                self.condition(a, part)?,
                self.condition(b, part)?,
            ])),
            F::In { value, candidates } => self.within(value, candidates, part)?,
            F::NotIn { value, candidates } => {
                Expression::Not(Box::new(self.within(value, candidates, part)?))
            }
            other => {
                let feature = DatalogFeature::Filter(other.kind());
                return Err(UnsupportedExpression::Feature(feature));
            }
        })
    }
    fn within<O>(
        &mut self,
        value: &O,
        candidates: &[O],
        part: &mut impl FnMut(&mut Self, &O) -> Translated<T, E>,
    ) -> Translated<T, E> {
        let value = Box::new(part(self, value)?);
        let candidates = candidates.iter().map(|one| part(self, one));
        Ok(Expression::In(value, candidates.collect::<Result<_, _>>()?))
    }
    pub fn value(&mut self, expression: &BindExpr) -> Translated<T, E> {
        use BindExpr as B;
        let (function, arguments): (_, &[&BindExpr]) = match expression {
            B::Term(term) => return self.operand(term),
            B::Boolean(filter) => {
                return self.condition(filter, &mut |this, part: &BindExpr| this.value(part));
            }
            B::If {
                condition,
                then_branch,
                else_branch,
            } => {
                return Ok(Expression::If(Box::new([
                    self.value(condition)?,
                    self.value(then_branch)?,
                    self.value(else_branch)?,
                ])));
            }
            B::Coalesce(choices) => {
                let choices = choices.iter().map(|choice| self.value(choice));
                return Ok(Expression::Coalesce(choices.collect::<Result<_, _>>()?));
            }
            // Which one it is, is known once the rule is complete.
            B::FreshBNode => return Ok(Expression::new_term(NewTerm::BlankNode)),
            B::BNode(text) => {
                let text = self.value(text)?;
                return Ok(Expression::new_blank_node_for(text));
            }
            B::Now => return Ok(Expression::Call(Function::Now, Vec::new())),
            B::Uuid => return Ok(Expression::new_term(NewTerm::Uuid)),
            B::StrUuid => return Ok(Expression::new_term(NewTerm::UuidText)),
            B::Add(a, b) => return self.calculate(Operation::Add, a, b),
            B::Sub(a, b) => return self.calculate(Operation::Subtract, a, b),
            B::Mul(a, b) => return self.calculate(Operation::Multiply, a, b),
            B::Div(a, b) => return self.calculate(Operation::Divide, a, b),
            B::Replace {
                value,
                pattern,
                replacement,
                flags: Some(flags),
            } => (Function::Replace, &[value, pattern, replacement, flags]),
            B::Replace {
                value,
                pattern,
                replacement,
                ..
            } => (Function::Replace, &[value, pattern, replacement]),
            B::Concat(parts) => {
                let parts = parts.iter().map(|part| self.value(part));
                return Ok(Expression::Call(
                    Function::Concat,
                    parts.collect::<Result<_, _>>()?,
                ));
            }
            B::SubStr {
                value,
                start,
                len: Some(length),
            } => (Function::SubStr, &[value, start, length]),
            B::SubStr { value, start, .. } => (Function::SubStr, &[value, start]),
            B::StrBefore(a, b) => (Function::StrBefore, &[a, b]),
            B::StrAfter(a, b) => (Function::StrAfter, &[a, b]),
            B::StrDt(a, b) => (Function::StrDt, &[a, b]),
            B::StrLang(a, b) => (Function::StrLang, &[a, b]),
            B::StrLangDir {
                lexical,
                language,
                direction,
            } => (Function::StrLangDir, &[lexical, language, direction]),
            B::IriWithBase(a, b) => (Function::Iri, &[a, b]),
            B::TripleTermFunction(TripleTermFunction::Triple {
                subject,
                predicate,
                object,
            }) => (Function::Triple, &[subject, predicate, object]),
            B::TripleTermFunction(TripleTermFunction::Subject(a)) => (Function::Subject, &[a]),
            B::TripleTermFunction(TripleTermFunction::Predicate(a)) => (Function::Predicate, &[a]),
            B::TripleTermFunction(TripleTermFunction::Object(a)) => (Function::Object, &[a]),
            other => match Self::with_one_argument(other) {
                Some((function, argument)) => (function, &[argument]),
                None => {
                    let feature = DatalogFeature::Binding(other.kind());
                    return Err(UnsupportedExpression::Feature(feature));
                }
            },
        };
        let arguments = arguments.iter().map(|argument| self.value(argument));
        Ok(Expression::Call(
            function,
            arguments.collect::<Result<_, _>>()?,
        ))
    }
    fn with_one_argument(expression: &BindExpr) -> Option<(Function, &BindExpr)> {
        use BindExpr as B;
        Some(match expression {
            B::Pos(a) => (Function::Plus, a),
            B::Neg(a) => (Function::Minus, a),
            B::Abs(a) => (Function::Abs, a),
            B::Ceil(a) => (Function::Ceil, a),
            B::Floor(a) => (Function::Floor, a),
            B::Round(a) => (Function::Round, a),
            B::Str(a) => (Function::Str, a),
            B::Lang(a) => (Function::Lang, a),
            B::LangDir(a) => (Function::LangDir, a),
            B::Datatype(a) => (Function::Datatype, a),
            B::Iri(a) => (Function::Iri, a),
            B::StrLen(a) => (Function::StrLen, a),
            B::UCase(a) => (Function::UCase, a),
            B::LCase(a) => (Function::LCase, a),
            B::EncodeForUri(a) => (Function::EncodeForUri, a),
            B::Md5(a) => (Function::Digest(Digest::Md5), a),
            B::Sha1(a) => (Function::Digest(Digest::Sha1), a),
            B::Sha256(a) => (Function::Digest(Digest::Sha256), a),
            B::Sha384(a) => (Function::Digest(Digest::Sha384), a),
            B::Sha512(a) => (Function::Digest(Digest::Sha512), a),
            B::Year(a) => (Function::Year, a),
            B::Month(a) => (Function::Month, a),
            B::Day(a) => (Function::Day, a),
            B::Hours(a) => (Function::Hours, a),
            B::Minutes(a) => (Function::Minutes, a),
            B::Seconds(a) => (Function::Seconds, a),
            B::Timezone(a) => (Function::Timezone, a),
            B::Tz(a) => (Function::Tz, a),
            B::CastBoolean(a) => (Function::Cast(Cast::Boolean), a),
            B::CastInteger(a) => (Function::Cast(Cast::Integer), a),
            B::CastDecimal(a) => (Function::Cast(Cast::Decimal), a),
            B::CastFloat(a) => (Function::Cast(Cast::Float), a),
            B::CastDouble(a) => (Function::Cast(Cast::Double), a),
            B::CastDateTime(a) => (Function::Cast(Cast::DateTime), a),
            B::CastString(a) => (Function::Cast(Cast::String), a),
            _ => return None,
        })
    }
    fn calculate(&mut self, operation: Operation, a: &BindExpr, b: &BindExpr) -> Translated<T, E> {
        let pair = Box::new([self.value(a)?, self.value(b)?]);
        Ok(Expression::Calculate(operation, pair))
    }
}
