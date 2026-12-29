use super::{
    Expression, Function,
    moment::Moment,
    new_term::{Owner, Scope},
    number::Number,
    pattern_cache::PatternCache,
    term_value::{Make, TermValue},
    text::{Joined, LanguageRange, Search},
};
use iri_rfc3987::{Iri, IriRef};
use rdf_structural_model::{
    BaseDirection, LanguageTag, Literal, LiteralFacets, Subject, Term, Triple,
};
use std::borrow::Cow;

type Value<'a> = Cow<'a, Term>;

/// Calculates expressions.
#[derive(Default)]
pub(crate) struct Evaluator {
    patterns: PatternCache,
    scope: Scope,
}
impl Evaluator {
    pub fn within(scope: Scope) -> Self {
        Self {
            scope,
            ..Self::default()
        }
    }
    /// The value of an expression, or `None` if it has none. `operand` has nothing for a
    /// variable without a value, which is an error like any other.
    pub fn value<'a, T>(
        &mut self,
        expression: &'a Expression<T>,
        operand: &impl Fn(&T) -> Option<&'a Term>,
    ) -> Option<Value<'a>> {
        match expression {
            Expression::Operand(value) => operand(value).map(Cow::Borrowed),
            Expression::If(parts) => {
                let [condition, yes, no] = parts.as_ref();
                let chosen = if self.truth(condition, operand)? {
                    yes
                } else {
                    no
                };
                self.value(chosen, operand)
            }
            Expression::Coalesce(choices) => {
                let mut choices = choices.iter();
                choices.find_map(|choice| self.value(choice, operand))
            }
            Expression::Calculate(operation, pair) => {
                let left = self.value(&pair[0], operand)?.number()?;
                let right = self.value(&pair[1], operand)?.number()?;
                Make::number(&operation.of(&left, &right)?).map(Cow::Owned)
            }
            Expression::Call(Function::New { kind, rule, place }, solution) => {
                let values = solution.iter().map(|value| self.value(value, operand));
                // bounded: the variables of one rule.
                let values: Vec<_> = values.collect();
                let (scope, rule, place) = (&self.scope, *rule, *place);
                Owner { scope, rule, place }
                    .term(*kind, &values)
                    .map(Cow::Owned)
            }
            Expression::Call(function, arguments) => {
                let values = arguments
                    .iter()
                    .map(|argument| self.value(argument, operand));
                // bounded: the arguments of one call.
                let values: Vec<_> = values.collect::<Option<_>>()?;
                self.call(*function, &values).map(Cow::Owned)
            }
            condition => Make::truth(self.truth(condition, operand)?).map(Cow::Owned),
        }
    }
    /// The effective boolean value of an expression.
    pub fn truth<'a, T>(
        &mut self,
        expression: &'a Expression<T>,
        operand: &impl Fn(&T) -> Option<&'a Term>,
    ) -> Option<bool> {
        match expression {
            Expression::Truth(value) => Some(*value),
            Expression::Not(inner) => self.truth(inner, operand).map(|value| !value),
            // One side can be enough, also if the other has no value.
            Expression::And(pair) => match self.truth(&pair[0], operand) {
                Some(false) => Some(false),
                left => match self.truth(&pair[1], operand) {
                    Some(false) => Some(false),
                    right => left.and(right),
                },
            },
            Expression::Or(pair) => match self.truth(&pair[0], operand) {
                Some(true) => Some(true),
                left => match self.truth(&pair[1], operand) {
                    Some(true) => Some(true),
                    right => left.and(right),
                },
            },
            Expression::Compare(comparison, pair) => {
                let left = self.value(&pair[0], operand)?;
                let right = self.value(&pair[1], operand)?;
                comparison.holds(&left, &right)
            }
            Expression::In(value, candidates) => {
                // Without a value, no candidate can equal it.
                let value = self.value(value, operand);
                let mut answer = Some(false);
                for candidate in candidates {
                    let candidate = self.value(candidate, operand);
                    let equal = value.as_ref().zip(candidate.as_ref());
                    match equal.and_then(|(a, b)| super::Comparison::Equal.holds(a, b)) {
                        Some(true) => return Some(true),
                        Some(false) => {}
                        None => answer = None,
                    }
                }
                answer
            }
            other => self.value(other, operand)?.truth(),
        }
    }
    fn call(&mut self, function: Function, values: &[Value<'_>]) -> Option<Term> {
        if let Some(answer) = self.test(function, values) {
            return Make::truth(answer?);
        }
        let first = || values.first().map(AsRef::as_ref);
        let second = || values.get(1).map(AsRef::as_ref);
        match function {
            Function::Concat => Joined::of(values),
            Function::Now => self.scope.now.clone(),
            Function::Digest(digest) => Some(digest.of(first()?.plain_text()?)),
            Function::Str => match first()? {
                Term::Iri(iri) => Some(Make::text(iri.as_str())),
                Term::Literal(literal) => Some(Make::text(literal.lexical())),
                _ => None,
            },
            Function::Lang => match Self::facets(first()?)? {
                LiteralFacets::None => Some(Make::text("")),
                LiteralFacets::Language(language) | LiteralFacets::Directional { language, .. } => {
                    Some(Make::text(language.as_str()))
                }
            },
            Function::LangDir => match Self::facets(first()?)? {
                LiteralFacets::Directional { direction, .. } => {
                    Some(Make::text(direction.as_str()))
                }
                _ => Some(Make::text("")),
            },
            Function::Datatype => {
                let literal = first()?.literal_value()?;
                Some(Term::Iri(literal.metadata().datatype().clone()))
            }
            Function::Iri => Self::iri(first()?, second()),
            Function::StrLang => {
                let language = LanguageTag::try_new(second()?.plain_text()?.to_owned()).ok()?;
                let text = first()?.plain_text()?;
                Some(Term::Literal(Literal::language_tagged(text, language)))
            }
            Function::StrLangDir => {
                let language = LanguageTag::try_new(second()?.plain_text()?.to_owned()).ok()?;
                let direction = Self::direction(values.get(2)?.plain_text()?)?;
                let text = first()?.plain_text()?;
                let literal = Literal::directional(text, language, direction);
                Some(Term::Literal(literal))
            }
            Function::StrDt => match second()? {
                Term::Iri(datatype) => {
                    Make::typed(first()?.plain_text()?.to_owned(), datatype.as_str())
                }
                _ => None,
            },
            Function::Triple => {
                let subject = match first()? {
                    Term::Iri(iri) => Subject::Iri(iri.clone()),
                    Term::BlankNode(node) => Subject::BlankNode(node.clone()),
                    _ => return None,
                };
                let Term::Iri(predicate) = second()? else {
                    return None;
                };
                let object = values.get(2)?.as_ref().clone();
                let triple = Triple::new(subject, predicate.clone(), object);
                Some(Term::Triple(Box::new(triple)))
            }
            Function::Subject | Function::Predicate | Function::Object => {
                let Term::Triple(triple) = first()? else {
                    return None;
                };
                Some(match function {
                    Function::Subject => match triple.subject() {
                        Subject::Iri(iri) => Term::Iri(iri.clone()),
                        Subject::BlankNode(node) => Term::BlankNode(node.clone()),
                        Subject::Extension(never) => match *never {},
                    },
                    Function::Predicate => Term::Iri(triple.predicate().clone()),
                    _ => triple.object().clone(),
                })
            }
            Function::SubStr => {
                let length = match values.get(2) {
                    Some(length) => Some(length.number()?),
                    None => None,
                };
                first()?.text()?.part(&second()?.number()?, length.as_ref())
            }
            Function::StrLen => Make::number(&first()?.text()?.length()),
            Function::UCase => {
                let text = first()?.text()?;
                text.with(text.lexical.to_uppercase())
            }
            Function::LCase => {
                let text = first()?.text()?;
                text.with(text.lexical.to_lowercase())
            }
            Function::EncodeForUri => Some(first()?.text()?.encoded()),
            Function::StrBefore => Search::new(first()?, second()?)?.before(),
            Function::StrAfter => Search::new(first()?, second()?)?.after(),
            Function::Replace => {
                let text = first()?.text()?;
                let replacement = values.get(2)?.plain_text()?;
                let pattern = self.pattern(second()?, values.get(3))?;
                text.with(pattern.replace(text.lexical, replacement)?)
            }
            Function::Plus
            | Function::Minus
            | Function::Abs
            | Function::Ceil
            | Function::Floor
            | Function::Round => Self::numeric(function, &first()?.number()?),
            Function::Cast(cast) => cast.of(first()?),
            moment => Self::moment(moment, &Moment::of(first()?)?),
        }
    }
    /// The answer of a function that is a condition. The outer `None` is for the others.
    #[expect(clippy::option_option, reason = "a condition can also have no value")]
    fn test(&mut self, function: Function, values: &[Value<'_>]) -> Option<Option<bool>> {
        let first = values.first()?.as_ref();
        let search = || Search::new(first, values.get(1)?);
        Some(match function {
            Function::SameTerm => values.get(1).map(|second| *first == **second),
            Function::IsIri => Some(matches!(first, Term::Iri(_))),
            Function::IsBlank => Some(matches!(first, Term::BlankNode(_))),
            Function::IsLiteral => Some(matches!(first, Term::Literal(_))),
            Function::IsTriple => Some(matches!(first, Term::Triple(_))),
            // "Otherwise, the function returns false", also for what is no literal.
            Function::HasLang => Some(matches!(
                Self::facets(first),
                Some(LiteralFacets::Language(_) | LiteralFacets::Directional { .. })
            )),
            Function::HasLangDir => Some(matches!(
                Self::facets(first),
                Some(LiteralFacets::Directional { .. })
            )),
            Function::IsNumeric => Some(first.number().is_some()),
            Function::Contains => search().map(|search| search.contains()),
            Function::StrStarts => search().map(|search| search.starts()),
            Function::StrEnds => search().map(|search| search.ends()),
            Function::LangMatches => first.plain_text().and_then(|tag| {
                let range = values.get(1)?.plain_text()?;
                Some(LanguageRange(range).includes(tag))
            }),
            Function::Regex => first.text().and_then(|text| {
                let pattern = self.pattern(values.get(1)?, values.get(2))?;
                Some(pattern.matches(text.lexical))
            }),
            _ => return None,
        })
    }
    fn pattern(
        &mut self,
        pattern: &Term,
        flags: Option<&Value<'_>>,
    ) -> Option<&crate::shacl::pattern::TextPattern> {
        let flags = match flags {
            Some(flags) => flags.plain_text()?,
            None => "",
        };
        self.patterns.get(pattern.plain_text()?, flags)
    }
    fn facets(term: &Term) -> Option<&LiteralFacets> {
        Some(term.literal_value()?.metadata().facets())
    }
    /// Only lowercase is a direction.
    fn direction(text: &str) -> Option<BaseDirection> {
        let mut all = [BaseDirection::Ltr, BaseDirection::Rtl].into_iter();
        all.find(|direction| direction.as_str() == text)
    }
    fn iri(value: &Term, base: Option<&Term>) -> Option<Term> {
        if let Term::Iri(_) = value {
            return Some(value.clone());
        }
        let text = value.plain_text()?;
        let iri = match base {
            Some(Term::Iri(base)) => IriRef::parse(text).ok()?.resolve_against(base).ok()?,
            _ => Iri::parse(text).ok()?.to_owned(),
        };
        Some(Term::Iri(iri))
    }
    fn numeric(function: Function, number: &Number) -> Option<Term> {
        Make::number(&match function {
            Function::Minus => number.negated(),
            Function::Abs => number.absolute(),
            Function::Ceil => number.ceiling(),
            Function::Floor => number.floor(),
            Function::Round => number.rounded(),
            _ => number.clone(),
        })
    }
    fn moment(function: Function, moment: &Moment) -> Option<Term> {
        let part = match function {
            Function::Year => &moment.year,
            Function::Month => &moment.month,
            Function::Day => &moment.day,
            Function::Hours => &moment.hours,
            Function::Minutes => &moment.minutes,
            Function::Seconds => &moment.seconds,
            Function::Tz => return Some(Make::text(moment.zone.as_str())),
            Function::Timezone => return moment.offset(),
            _ => return None,
        };
        Make::number(part.as_ref()?)
    }
}
