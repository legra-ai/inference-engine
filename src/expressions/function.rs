/// A function that has a value whenever its arguments are of the right kind. The parser
/// checks how many there are.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Function {
    SameTerm,
    IsIri,
    IsBlank,
    IsLiteral,
    IsNumeric,
    IsTriple,
    HasLang,
    HasLangDir,
    Str,
    Lang,
    LangDir,
    LangMatches,
    Datatype,
    /// The base is a second argument, if there is one.
    Iri,
    StrLang,
    StrLangDir,
    StrDt,
    /// A new triple term of three terms.
    Triple,
    /// The term that belongs to a rule, a place in it, and the values of a solution.
    New {
        kind: NewTerm,
        rule: usize,
        place: usize,
    },
    Subject,
    Predicate,
    Object,
    Plus,
    Minus,
    Abs,
    Ceil,
    Floor,
    Round,
    Concat,
    SubStr,
    StrLen,
    UCase,
    LCase,
    EncodeForUri,
    Digest(Digest),
    Contains,
    StrStarts,
    StrEnds,
    StrBefore,
    StrAfter,
    Regex,
    Replace,
    Year,
    Month,
    Day,
    Hours,
    Minutes,
    Seconds,
    Timezone,
    Tz,
    /// The time of the run, which is the same everywhere.
    Now,
    Cast(Cast),
}
impl Function {
    /// The datatype of XML Schema that the value has, whatever the arguments have.
    pub(super) const fn datatype(self) -> Option<&'static str> {
        use Function as F;
        Some(match self {
            F::StrLen | F::Year | F::Month | F::Day | F::Hours | F::Minutes => "integer",
            // Smaller types of integers become this one.
            F::Plus | F::Minus | F::Abs | F::Ceil | F::Floor | F::Round => "integer",
            F::Seconds => "decimal",
            F::Timezone => "dayTimeDuration",
            F::Now => "dateTime",
            F::Cast(cast) => cast.name(),
            _ if self.is_condition() => "boolean",
            _ => return None,
        })
    }
    /// Whether the value is always true or false.
    pub(super) const fn is_condition(self) -> bool {
        use Function as F;
        matches!(
            self,
            F::SameTerm
                | F::IsIri
                | F::IsBlank
                | F::IsLiteral
                | F::IsNumeric
                | F::IsTriple
                | F::HasLang
                | F::HasLangDir
                | F::LangMatches
                | F::Contains
                | F::StrStarts
                | F::StrEnds
                | F::Regex
        )
    }
}
/// What a rule can make for a solution.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NewTerm {
    BlankNode,
    /// The IRI of a UUID.
    Uuid,
    /// The text of a UUID.
    UuidText,
    /// A blank node for a text. In one solution, the same text gives the same one.
    BlankNodeFor,
}
/// The hash functions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Digest {
    Md5,
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}
/// The datatypes that a value can be cast to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Cast {
    Boolean,
    Integer,
    Decimal,
    Float,
    Double,
    DateTime,
    String,
}
