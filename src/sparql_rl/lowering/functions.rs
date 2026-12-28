use super::LoweringErrorReason;
use super::expressions::Lowered;
use crate::sparql_syntax::{BuiltInCall, BuiltInFunction as Function, Expression};
use datalog_structural_model::{BindExpr, TripleTermFunction};

impl BuiltInCall {
    /// The expression for the value of a function that is no condition.
    pub(super) fn value(&self) -> Lowered<BindExpr> {
        let mut arguments = self.arguments.iter().map(Expression::value);
        // The parser checks how many arguments each function has.
        let mut next = || match arguments.next() {
            Some(argument) => argument.map(Box::new),
            None => Err(LoweringErrorReason::Function(self.function)),
        };
        Ok(match self.function {
            Function::Str => BindExpr::Str(next()?),
            Function::Lang => BindExpr::Lang(next()?),
            Function::LangDir => BindExpr::LangDir(next()?),
            Function::Datatype => BindExpr::Datatype(next()?),
            Function::Iri | Function::Uri => {
                let value = next()?;
                match &self.base {
                    Some(base) => {
                        BindExpr::IriWithBase(value, Box::new(Expression::constant(base)))
                    }
                    None => BindExpr::Iri(value),
                }
            }
            Function::BNode if self.arguments.is_empty() => BindExpr::FreshBNode,
            Function::BNode => BindExpr::BNode(next()?),
            Function::Abs => BindExpr::Abs(next()?),
            Function::Ceil => BindExpr::Ceil(next()?),
            Function::Floor => BindExpr::Floor(next()?),
            Function::Round => BindExpr::Round(next()?),
            Function::Concat => {
                let parts = self.arguments.iter().map(Expression::value);
                BindExpr::Concat(parts.collect::<Lowered<_>>()?)
            }
            Function::SubStr => BindExpr::SubStr {
                value: next()?,
                start: next()?,
                len: self.arguments.get(2).map(|_| next()).transpose()?,
            },
            Function::StrLen => BindExpr::StrLen(next()?),
            Function::Replace => BindExpr::Replace {
                value: next()?,
                pattern: next()?,
                replacement: next()?,
                flags: self.arguments.get(3).map(|_| next()).transpose()?,
            },
            Function::UCase => BindExpr::UCase(next()?),
            Function::LCase => BindExpr::LCase(next()?),
            Function::EncodeForUri => BindExpr::EncodeForUri(next()?),
            Function::StrBefore => BindExpr::StrBefore(next()?, next()?),
            Function::StrAfter => BindExpr::StrAfter(next()?, next()?),
            Function::Year => BindExpr::Year(next()?),
            Function::Month => BindExpr::Month(next()?),
            Function::Day => BindExpr::Day(next()?),
            Function::Hours => BindExpr::Hours(next()?),
            Function::Minutes => BindExpr::Minutes(next()?),
            Function::Seconds => BindExpr::Seconds(next()?),
            Function::Timezone => BindExpr::Timezone(next()?),
            Function::Tz => BindExpr::Tz(next()?),
            Function::Md5 => BindExpr::Md5(next()?),
            Function::Sha1 => BindExpr::Sha1(next()?),
            Function::Sha256 => BindExpr::Sha256(next()?),
            Function::Sha384 => BindExpr::Sha384(next()?),
            Function::Sha512 => BindExpr::Sha512(next()?),
            Function::Now => BindExpr::Now,
            Function::Uuid => BindExpr::Uuid,
            Function::StrUuid => BindExpr::StrUuid,
            Function::If => BindExpr::If {
                condition: next()?,
                then_branch: next()?,
                else_branch: next()?,
            },
            Function::StrLang => BindExpr::StrLang(next()?, next()?),
            Function::StrLangDir => BindExpr::StrLangDir {
                lexical: next()?,
                language: next()?,
                direction: next()?,
            },
            Function::StrDt => BindExpr::StrDt(next()?, next()?),
            Function::Triple => {
                let triple = TripleTermFunction::triple(*next()?, *next()?, *next()?);
                BindExpr::TripleTermFunction(triple)
            }
            Function::Subject => {
                BindExpr::TripleTermFunction(TripleTermFunction::Subject(next()?))
            }
            Function::Predicate => {
                BindExpr::TripleTermFunction(TripleTermFunction::Predicate(next()?))
            }
            Function::Coalesce => {
                let choices = self.arguments.iter().map(Expression::value);
                BindExpr::Coalesce(choices.collect::<Lowered<_>>()?)
            }
            Function::Object => BindExpr::TripleTermFunction(TripleTermFunction::Object(next()?)),
            Function::Rand
            // A translation from SPARQL finds out where it is true.
            | Function::Bound
            // These are conditions.
            | Function::LangMatches
            | Function::Contains
            | Function::StrStarts
            | Function::StrEnds
            | Function::SameTerm
            | Function::IsIri
            | Function::IsUri
            | Function::IsBlank
            | Function::IsLiteral
            | Function::IsNumeric
            | Function::Regex
            | Function::IsTriple
            | Function::HasLang
            | Function::HasLangDir => return Err(LoweringErrorReason::Function(self.function)),
        })
    }
}
