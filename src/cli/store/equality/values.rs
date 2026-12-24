//! Whether two literals have the same value.
use super::super::{lexicon::Lexicon, texts::TextReader};
use crate::cli::{
    args::Args,
    datatypes::Mentions,
    id::{Id, TermClass},
    rdf::TermSyntax,
};
use rdf_reasoning::{
    NumericIdentityPolicy, Rdf12Datatype, RdfMappedDatatype, RdfMappedDatatypeSet,
    RdfSelectedDatatype, RdfSelectedValue, RdfValueIdentity, RdfValueSpace, XsdDatatype,
};
use rdf_structural_model::{BaseDirection, Literal, LiteralFacets};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io,
};

/// The predicate of an edge between two literals with one value. No term has this number.
pub(super) const SAME_VALUE: u64 = 0;

/// Which literals have a known value, and when two values are the same.
#[derive(Clone, Copy, Debug)]
pub(in crate::cli::store) struct Identity {
    pub policy: NumericIdentityPolicy,
    /// The datatypes whose literals have a value. Others are like unknown datatypes.
    pub map: RdfMappedDatatypeSet,
}
impl Identity {
    pub fn of(args: &Args) -> Self {
        Self {
            policy: args.numeric_identity(),
            map: args.recognized_datatypes(),
        }
    }
    /// The datatype of a literal, if it is recognized.
    pub fn datatype(&self, term: Id) -> Option<RdfMappedDatatype> {
        let datatype = term.class().datatype();
        datatype.filter(|datatype| self.map.contains(*datatype))
    }
    /// Whether the digits of a literal tell which others can have its value. By the policy
    /// `exact-number` that can also be a number of another value space, which is written in
    /// another way.
    fn has_digits(&self, datatype: RdfMappedDatatype) -> bool {
        let RdfMappedDatatype::Selected(datatype) = datatype else {
            return false;
        };
        self.policy != NumericIdentityPolicy::ExactNumber
            && datatype.value_space() == RdfValueSpace::Decimal
    }
}

/// The value of one literal.
#[derive(Eq, Hash, PartialEq)]
pub(super) enum Value {
    Datatype(RdfValueIdentity),
    /// Text in a language, whose tag has no case, with a base direction.
    Directed(String, String, BaseDirection),
}
impl Value {
    fn of(literal: &Literal<&str>, policy: NumericIdentityPolicy) -> Option<Self> {
        let lexical = literal.lexical();
        match literal.metadata().facets() {
            LiteralFacets::None => {}
            LiteralFacets::Language(language) => {
                let language = language.as_str();
                let value = RdfSelectedValue::interpret_language_string(lexical, language).ok()?;
                let datatype = RdfSelectedDatatype::PlainLiteral;
                return Some(Self::Datatype(value.into_identity(datatype, policy)));
            }
            LiteralFacets::Directional {
                language,
                direction,
            } => {
                let language = language.as_str().to_ascii_lowercase();
                return Some(Self::Directed(lexical.to_owned(), language, *direction));
            }
        }
        let datatype = literal.metadata().datatype().as_str();
        let (datatype, value) = match Mentions::datatype(datatype)? {
            RdfMappedDatatype::Default(Rdf12Datatype::String) => (
                RdfSelectedDatatype::Xsd(XsdDatatype::String),
                RdfSelectedValue::interpret_string(lexical).ok(),
            ),
            RdfMappedDatatype::Default(_) => return None,
            RdfMappedDatatype::Selected(datatype) => (datatype, datatype.interpret(lexical).ok()),
        };
        Some(Self::Datatype(value?.into_identity(datatype, policy)))
    }
}

/// The digits of a valid decimal number, without those that make no difference.
///
/// Two numbers are the same if these are, so a literal does not have to be interpreted to
/// know which others to compare it with.
#[derive(Hash)]
struct Digits<'a> {
    negative: bool,
    whole: &'a str,
    fraction: &'a str,
}
impl<'a> Digits<'a> {
    /// The digits of a term in N-Triples syntax. A valid number has no escapes and no
    /// white space.
    fn of_term(text: &'a str) -> Option<Self> {
        let (lexical, _) = text.strip_prefix('"')?.split_once('"')?;
        let number = lexical.trim_start_matches(['+', '-']);
        let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
        let whole = whole.trim_start_matches('0');
        let fraction = fraction.trim_end_matches('0');
        let is_zero = whole.is_empty() && fraction.is_empty();
        Some(Self {
            negative: lexical.starts_with('-') && !is_zero,
            whole,
            fraction,
        })
    }
}

/// Compares literals of recognized datatypes. The value of the last one is kept.
pub(super) struct Values {
    identity: Identity,
    reader: TextReader,
    syntax: TermSyntax,
    /// The text of the literal that is read.
    text: Vec<u8>,
    last: Option<(u64, Option<Value>)>,
}
impl Values {
    pub fn new(lexicon: &Lexicon) -> Self {
        Self {
            identity: lexicon.identity(),
            reader: TextReader::new(lexicon.texts()),
            syntax: TermSyntax::new(),
            text: Vec::new(),
            last: None,
        }
    }
    /// Read the texts of some literals together, before they are compared.
    pub async fn expect(&mut self, literals: impl Iterator<Item = u64>) -> io::Result<()> {
        self.reader.fetch(literals.map(Id::from_number)).await
    }
    /// A hash that is the same whenever the value is. Other values can have it too, so it
    /// only tells which literals to compare. `None` where [`Self::read`] has no value.
    pub async fn hash(&mut self, literal: u64) -> io::Result<Option<u64>> {
        let mut hasher = DefaultHasher::new();
        let id = Id::from_number(literal);
        let Some(datatype) = self.datatype(id) else {
            return Ok(None);
        };
        if self.identity.has_digits(datatype) {
            let digits = Digits::of_term(self.reader.get(id).await?);
            digits.ok_or_else(Self::malformed)?.hash(&mut hasher);
        } else {
            let Some(value) = self.read(literal).await? else {
                return Ok(None);
            };
            value.hash(&mut hasher);
        }
        Ok(Some(hasher.finish()))
    }
    /// The datatype of a literal that is valid for it.
    fn datatype(&self, id: Id) -> Option<RdfMappedDatatype> {
        let valid = matches!(id.class(), TermClass::Literal(_));
        self.identity.datatype(id).filter(|_| valid)
    }
    fn malformed() -> io::Error {
        io::Error::other("scratch literal is malformed")
    }
    /// `None` if the literal is ill-typed, too long to interpret, or of a datatype that is
    /// not recognized.
    pub async fn read(&mut self, literal: u64) -> io::Result<Option<Value>> {
        let id = Id::from_number(literal);
        if self.datatype(id).is_none() {
            return Ok(None);
        }
        self.text.clear();
        self.text.extend(self.reader.get(id).await?.bytes());
        let literal = self.syntax.literal(&mut self.text)?;
        Ok(Value::of(&literal, self.identity.policy))
    }
    /// Whether two different literals are known to have the same value. `kept` is
    /// often the same as in the last call.
    pub async fn agree(&mut self, kept: u64, other: u64) -> io::Result<bool> {
        let known = match self.last.take() {
            Some((literal, value)) if literal == kept => value,
            _ => self.read(kept).await?,
        };
        let agree = known.is_some() && known == self.read(other).await?;
        self.last = Some((kept, known));
        Ok(agree)
    }
}
