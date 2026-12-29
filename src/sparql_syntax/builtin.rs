use serde::Serialize;
use std::fmt;

macro_rules! functions {
    ($($name:ident $keyword:literal $least:literal $most:expr;)+) => {
        /// A function that the grammar has a keyword for.
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
        #[non_exhaustive]
        pub enum BuiltInFunction {
            $(#[doc = concat!("`", $keyword, "`")] $name,)+
        }
        impl BuiltInFunction {
            /// Every function.
            pub const ALL: &'static [Self] = &[$(Self::$name),+];

            /// The keyword as the specification spells it.
            #[must_use]
            pub const fn keyword(self) -> &'static str {
                match self { $(Self::$name => $keyword),+ }
            }
            /// The least number of arguments.
            #[must_use]
            pub const fn least_arguments(self) -> usize {
                match self { $(Self::$name => $least),+ }
            }
            /// The largest number of arguments, unless there is no limit.
            #[must_use]
            pub const fn most_arguments(self) -> Option<usize> {
                match self { $(Self::$name => $most),+ }
            }
        }
    };
}
functions! {
    Str "STR" 1 Some(1);
    Lang "LANG" 1 Some(1);
    LangMatches "LANGMATCHES" 2 Some(2);
    LangDir "LANGDIR" 1 Some(1);
    Datatype "DATATYPE" 1 Some(1);
    Iri "IRI" 1 Some(1);
    Uri "URI" 1 Some(1);
    BNode "BNODE" 0 Some(1);
    Abs "ABS" 1 Some(1);
    Ceil "CEIL" 1 Some(1);
    Floor "FLOOR" 1 Some(1);
    Round "ROUND" 1 Some(1);
    Concat "CONCAT" 0 None;
    SubStr "SUBSTR" 2 Some(3);
    StrLen "STRLEN" 1 Some(1);
    Replace "REPLACE" 3 Some(4);
    UCase "UCASE" 1 Some(1);
    LCase "LCASE" 1 Some(1);
    EncodeForUri "ENCODE_FOR_URI" 1 Some(1);
    Contains "CONTAINS" 2 Some(2);
    StrStarts "STRSTARTS" 2 Some(2);
    StrEnds "STRENDS" 2 Some(2);
    StrBefore "STRBEFORE" 2 Some(2);
    StrAfter "STRAFTER" 2 Some(2);
    Year "YEAR" 1 Some(1);
    Month "MONTH" 1 Some(1);
    Day "DAY" 1 Some(1);
    Hours "HOURS" 1 Some(1);
    Minutes "MINUTES" 1 Some(1);
    Seconds "SECONDS" 1 Some(1);
    Timezone "TIMEZONE" 1 Some(1);
    Tz "TZ" 1 Some(1);
    Rand "RAND" 0 Some(0);
    Now "NOW" 0 Some(0);
    Uuid "UUID" 0 Some(0);
    StrUuid "STRUUID" 0 Some(0);
    If "IF" 3 Some(3);
    StrLang "STRLANG" 2 Some(2);
    StrLangDir "STRLANGDIR" 3 Some(3);
    StrDt "STRDT" 2 Some(2);
    SameTerm "sameTerm" 2 Some(2);
    IsIri "isIRI" 1 Some(1);
    IsUri "isURI" 1 Some(1);
    IsBlank "isBLANK" 1 Some(1);
    IsLiteral "isLITERAL" 1 Some(1);
    IsNumeric "isNUMERIC" 1 Some(1);
    HasLang "hasLANG" 1 Some(1);
    HasLangDir "hasLANGDIR" 1 Some(1);
    Regex "REGEX" 2 Some(3);
    IsTriple "isTRIPLE" 1 Some(1);
    Triple "TRIPLE" 3 Some(3);
    Subject "SUBJECT" 1 Some(1);
    Predicate "PREDICATE" 1 Some(1);
    Object "OBJECT" 1 Some(1);
    Bound "BOUND" 1 Some(1);
    Coalesce "COALESCE" 1 None;
    Md5 "MD5" 1 Some(1);
    Sha1 "SHA1" 1 Some(1);
    Sha256 "SHA256" 1 Some(1);
    Sha384 "SHA384" 1 Some(1);
    Sha512 "SHA512" 1 Some(1);
}
impl BuiltInFunction {
    pub(super) fn named(word: &str) -> Option<Self> {
        let mut all = Self::ALL.iter().copied();
        all.find(|function| function.keyword().eq_ignore_ascii_case(word))
    }
    /// Whether SPARQL queries have it, and the grammar of SPARQL RL does not.
    #[must_use]
    pub const fn is_for_queries(self) -> bool {
        matches!(
            self,
            Self::Bound
                | Self::Coalesce
                | Self::Rand
                | Self::Md5
                | Self::Sha1
                | Self::Sha256
                | Self::Sha384
                | Self::Sha512
        )
    }
    pub(super) fn takes(self, arguments: usize) -> bool {
        arguments >= self.least_arguments()
            && self.most_arguments().is_none_or(|most| arguments <= most)
    }
}
impl fmt::Display for BuiltInFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}
