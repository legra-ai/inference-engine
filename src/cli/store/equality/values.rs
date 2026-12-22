//! Whether two literals have the same value.
use super::super::{lexicon::Lexicon, texts::TextReader};
use crate::cli::{
    datatypes::Mentions,
    id::{Id, TermClass},
};
use oxrdf::{BaseDirection, Literal, Term};
use rdf_reasoning::{Rdf12Datatype, RdfMappedDatatype, RdfSelectedValue};
use std::{io, str::FromStr};

/// The value of one literal.
#[derive(Eq, PartialEq)]
enum Value {
    Datatype(RdfSelectedValue),
    /// Text in a language, whose tag has no case.
    Text(String, String, Option<BaseDirection>),
}
impl Value {
    fn of(literal: &Literal) -> Option<Self> {
        let lexical = literal.value();
        if let Some(language) = literal.language() {
            let language = language.to_ascii_lowercase();
            return Some(Self::Text(
                lexical.to_owned(),
                language,
                literal.direction(),
            ));
        }
        let value = match Mentions::datatype(literal.datatype().as_str())? {
            RdfMappedDatatype::Default(Rdf12Datatype::String) => {
                RdfSelectedValue::interpret_string(lexical).ok()
            }
            RdfMappedDatatype::Default(_) => None,
            RdfMappedDatatype::Selected(datatype) => datatype.interpret(lexical).ok(),
        };
        value.map(Self::Datatype)
    }
}

/// Compares literals of mapped datatypes. The value of the last one is kept.
pub(super) struct Values {
    reader: TextReader,
    last: Option<(u64, Option<Value>)>,
}
impl Values {
    pub fn new(lexicon: &Lexicon) -> Self {
        Self {
            reader: TextReader::new(lexicon.texts()),
            last: None,
        }
    }
    /// `None` if the literal is ill-typed, or too long to interpret.
    async fn read(&mut self, literal: u64) -> io::Result<Option<Value>> {
        let id = Id::from_number(literal);
        if !matches!(id.class(), TermClass::Literal(Some(_))) {
            return Ok(None);
        }
        let text = self.reader.get(id).await?;
        match Term::from_str(text).map_err(io::Error::other)? {
            Term::Literal(literal) => Ok(Value::of(&literal)),
            _ => Err(io::Error::other("scratch literal is malformed")),
        }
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
