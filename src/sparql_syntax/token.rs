//! What a text consists of, before any grammar.
use std::fmt;

macro_rules! punctuation {
    ($($name:ident = $text:literal),+ $(,)?) => {
        /// Tokens with one spelling. Longer spellings come before their beginnings.
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub(crate) enum Punctuation { $($name),+ }
        impl Punctuation {
            pub(super) const ALL: &'static [Self] = &[$(Self::$name),+];
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$name => $text),+ }
            }
        }
    };
}
punctuation! {
    OpenTripleTerm = "<<(", CloseTripleTerm = ")>>",
    OpenReified = "<<", CloseReified = ">>", OpenAnnotation = "{|", CloseAnnotation = "|}",
    LessOrEqual = "<=", GreaterOrEqual = ">=", NotEqual = "!=", Assign = ":=",
    Or = "||", And = "&&", Datatype = "^^",
    Less = "<", Greater = ">", Equal = "=", Not = "!", Caret = "^", Tilde = "~",
    OpenBrace = "{", CloseBrace = "}", OpenBracket = "[", CloseBracket = "]",
    OpenParenthesis = "(", CloseParenthesis = ")",
    Bar = "|", Question = "?",
    Dot = ".", Semicolon = ";", Comma = ",", Star = "*", Slash = "/", Plus = "+", Minus = "-",
}

/// How a number is written, which decides its datatype.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NumberForm {
    Integer,
    Decimal,
    Double,
}

/// The sign that is part of a number.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Sign {
    Plus,
    Minus,
}
impl Sign {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Plus => "+",
            Self::Minus => "-",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Token {
    /// An IRI reference without its brackets, escapes decoded.
    Iri(String),
    /// A prefixed name, escapes decoded. The local part can be empty.
    PrefixedName {
        prefix: String,
        local: String,
    },
    BlankNodeLabel(String),
    Variable(String),
    /// A language tag and possibly a direction, without the `@`.
    Language(String),
    Number {
        sign: Option<Sign>,
        form: NumberForm,
        digits: String,
    },
    String {
        value: String,
        /// Written between three quotation marks on each side.
        long: bool,
    },
    /// A keyword, or anything that looks like one.
    Word(String),
    Punctuation(Punctuation),
    End,
}
impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Iri(iri) => write!(f, "<{}>", Excerpt(iri)),
            Self::PrefixedName { prefix, local } => {
                write!(f, "{}:{}", Excerpt(prefix), Excerpt(local))
            }
            Self::BlankNodeLabel(label) => write!(f, "_:{}", Excerpt(label)),
            Self::Variable(name) => write!(f, "?{}", Excerpt(name)),
            Self::Language(tag) => write!(f, "@{}", Excerpt(tag)),
            Self::Number { sign, digits, .. } => {
                write!(f, "{}{}", sign.map_or("", Sign::as_str), Excerpt(digits))
            }
            Self::String { value, .. } => write!(f, "the string {:?}", Excerpt(value).to_string()),
            Self::Word(word) => write!(f, "\"{}\"", Excerpt(word)),
            Self::Punctuation(Punctuation::Less) => f.write_str(
                "\"<\", which starts no IRI here: an IRI ends with \">\" and has no spaces, \
                 quotation marks, braces, \"|\", \"^\", \"`\" or \"\\\" in it",
            ),
            Self::Punctuation(punctuation) => write!(f, "{:?}", punctuation.as_str()),
            Self::End => f.write_str("the end of the text"),
        }
    }
}

/// The start of a text from the input, short enough for a message.
struct Excerpt<'a>(&'a str);
impl fmt::Display for Excerpt<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const LONGEST: usize = 60;
        match self.0.char_indices().nth(LONGEST) {
            Some((end, _)) => write!(f, "{}...", &self.0[..end]),
            None => f.write_str(self.0),
        }
    }
}
