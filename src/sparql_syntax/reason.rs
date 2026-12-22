use super::BuiltInFunction;
use serde::Serialize;
use std::fmt;

/// What is wrong with a text.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum SyntaxErrorReason {
    /// The text continues with something else than the grammar allows.
    Unexpected {
        /// What can stand here.
        expected: String,
        /// What stands here.
        found: String,
    },
    /// A character that starts no token.
    UnexpectedCharacter(char),
    /// A string without its closing quotation mark.
    UnterminatedString,
    /// A line break in a string that has single quotation marks around it.
    LineBreakInString,
    /// A backslash followed by something that is no escape at this place.
    InvalidEscape(String),
    /// A numeric escape for something that is no Unicode character.
    InvalidCharacterCode(String),
    /// Text that is no IRI.
    InvalidIri {
        /// The IRI after prefix and base are filled in.
        iri: String,
        /// What its parser reports.
        problem: String,
    },
    /// A relative IRI, but the text has no base.
    MissingBase(String),
    /// A prefix without a `PREFIX` declaration before it.
    UndeclaredPrefix(String),
    /// A language tag that is not well-formed.
    InvalidLanguageTag {
        /// The tag as written.
        tag: String,
        /// What its parser reports.
        problem: String,
    },
    /// A base direction other than `ltr` or `rtl`.
    InvalidDirection(String),
    /// `rdf:langString` or `rdf:dirLangString` written as a datatype.
    LanguageDatatype(String),
    /// A variable among data.
    VariableInData(String),
    /// A path with a reifier or annotation. Only one predicate can have these.
    AnnotatedPath,
    /// A name that is no function.
    UnknownFunction(String),
    /// A function with too few or too many arguments.
    ArgumentCount {
        /// The function.
        function: BuiltInFunction,
        /// How many arguments it has here.
        found: usize,
    },
    /// The text is longer than the limit.
    TextTooLong {
        /// Bytes of the text.
        bytes: usize,
        /// The most that is allowed.
        limit: usize,
    },
    /// All terms together, with shorthand written out, are longer than the limit.
    TermsTooLong {
        /// The most bytes that are allowed.
        limit: usize,
    },
    /// Expressions, terms or paths are nested deeper than the limit.
    NestedTooDeep {
        /// The most levels that are allowed.
        limit: usize,
    },
}
impl SyntaxErrorReason {
    pub(super) fn arguments(function: BuiltInFunction) -> String {
        match (function.least_arguments(), function.most_arguments()) {
            (0, Some(0)) => "no arguments".to_owned(),
            (least, None) => format!("{least} or more arguments"),
            (1, Some(1)) => "one argument".to_owned(),
            (least, Some(most)) if least == most => format!("{least} arguments"),
            (least, Some(most)) => format!("{least} to {most} arguments"),
        }
    }
}
impl fmt::Display for SyntaxErrorReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unexpected { expected, found } => {
                write!(f, "expected {expected}, but found {found}")
            }
            Self::UnexpectedCharacter(character) => {
                write!(f, "the character {character:?} cannot stand here")
            }
            Self::UnterminatedString => f.write_str("this string has no closing quotation mark"),
            Self::LineBreakInString => f.write_str(
                "a string between single quotation marks cannot contain a line break; \
                 use three quotation marks on each side, or \\n",
            ),
            Self::InvalidEscape(escape) => write!(f, "{escape} is not an escape sequence here"),
            Self::InvalidCharacterCode(escape) => {
                write!(f, "{escape} does not stand for a Unicode character")
            }
            Self::InvalidIri { iri, problem } => write!(f, "<{iri}> is not an IRI: {problem}"),
            Self::MissingBase(iri) => write!(
                f,
                "the relative IRI <{iri}> needs a base; add a BASE declaration before it"
            ),
            Self::UndeclaredPrefix(prefix) => write!(
                f,
                "the prefix {prefix}: is not declared; add PREFIX {prefix}: <...> before it"
            ),
            Self::InvalidLanguageTag { tag, problem } => {
                write!(f, "@{tag} is not a language tag: {problem}")
            }
            Self::InvalidDirection(direction) => write!(
                f,
                "the base direction --{direction} does not exist; use --ltr or --rtl"
            ),
            Self::LanguageDatatype(datatype) => write!(
                f,
                "the datatype <{datatype}> needs a language; write a language tag, \
                 as in \"text\"@en, and not the datatype"
            ),
            Self::VariableInData(variable) => {
                write!(f, "data cannot contain a variable, but has {variable}")
            }
            Self::AnnotatedPath => {
                f.write_str("a reifier or annotation needs one predicate before it, not a path")
            }
            Self::UnknownFunction(name) => write!(
                f,
                "{name} is not a function here; functions of your own are called by IRI"
            ),
            Self::ArgumentCount { function, found } => write!(
                f,
                "{function} takes {}, but has {found}",
                Self::arguments(*function)
            ),
            Self::TextTooLong { bytes, limit } => {
                write!(f, "the text has {bytes} bytes; the limit is {limit}")
            }
            Self::TermsTooLong { limit } => write!(
                f,
                "with prefixes and lists written out, the terms up to here need more than {limit} bytes"
            ),
            Self::NestedTooDeep { limit } => {
                write!(f, "this is nested deeper than the limit of {limit} levels")
            }
        }
    }
}
