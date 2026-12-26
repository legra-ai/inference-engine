use super::Parser;
use crate::sparql_syntax::token::{NumberForm, Sign, Token};
use crate::sparql_syntax::{Position, SyntaxError, SyntaxErrorReason, Variable};
use iri_rfc3987::Iri;
use rdf_structural_model::{BaseDirection, LanguageTag, Literal};

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

impl Parser<'_> {
    /// An IRI of the RDF vocabulary.
    pub(super) fn rdf_iri(local: &str) -> Iri<String> {
        Iri::<String>::known(&[RDF, local].concat())
    }
    pub(super) fn at_literal(&self) -> bool {
        matches!(self.token, Token::String { .. } | Token::Number { .. })
            || self.at_word("true")
            || self.at_word("false")
    }
    /// A string, number or truth value.
    pub fn literal(&mut self) -> Result<Literal, SyntaxError> {
        let position = self.position();
        match self.take()? {
            Token::String { value, .. } => self.string_literal(value),
            Token::Number { sign, form, digits } => {
                Self::number_literal(position, sign, form, &digits)
            }
            Token::Word(word) => Self::typed(
                position,
                word.to_ascii_lowercase(),
                &[XSD, "boolean"].concat(),
            ),
            token => Err(SyntaxError::new(
                position,
                SyntaxErrorReason::Unexpected {
                    expected: "a literal".to_owned(),
                    found: token.to_string(),
                },
            )),
        }
    }
    pub(super) fn number_literal(
        position: Position,
        sign: Option<Sign>,
        form: NumberForm,
        digits: &str,
    ) -> Result<Literal, SyntaxError> {
        let datatype = match form {
            NumberForm::Integer => "integer",
            NumberForm::Decimal => "decimal",
            NumberForm::Double => "double",
        };
        let sign = sign.map_or("", Sign::as_str);
        Self::typed(position, [sign, digits].concat(), &[XSD, datatype].concat())
    }
    fn typed(position: Position, value: String, datatype: &str) -> Result<Literal, SyntaxError> {
        Self::with_datatype(position, value, Iri::<String>::known(datatype))
    }
    fn with_datatype(
        position: Position,
        value: String,
        datatype: Iri<String>,
    ) -> Result<Literal, SyntaxError> {
        let name = datatype.as_str().to_owned();
        // Only the two datatypes of strings with a language are refused.
        Literal::typed(value, datatype)
            .map_err(|_| SyntaxError::new(position, SyntaxErrorReason::LanguageDatatype(name)))
    }
    fn string_literal(&mut self, value: String) -> Result<Literal, SyntaxError> {
        use crate::sparql_syntax::token::Punctuation;
        if self.accept(Punctuation::Datatype)? {
            let position = self.position();
            let datatype = self.iri()?;
            return Self::with_datatype(position, value, datatype);
        }
        let Token::Language(written) = &self.token else {
            return Ok(Literal::string(value));
        };
        let (tag, direction) = match written.split_once("--") {
            Some((tag, direction)) => (tag, Some(direction)),
            None => (written.as_str(), None),
        };
        let direction = match direction {
            None => None,
            Some("ltr") => Some(BaseDirection::Ltr),
            Some("rtl") => Some(BaseDirection::Rtl),
            Some(other) => {
                return Err(self.error(SyntaxErrorReason::InvalidDirection(other.to_owned())));
            }
        };
        let language = LanguageTag::try_new(tag.to_owned()).map_err(|problem| {
            self.error(SyntaxErrorReason::InvalidLanguageTag {
                tag: tag.to_owned(),
                problem: problem.to_string(),
            })
        })?;
        self.take()?;
        Ok(match direction {
            None => Literal::language_tagged(value, language),
            Some(direction) => Literal::directional(value, language, direction),
        })
    }
    pub fn variable(&mut self) -> Result<Variable, SyntaxError> {
        #[cfg(feature = "engine")]
        if self.at_path_variable()
            && self.path != crate::sparql_syntax::query::PathVariable::Ordinary
        {
            return Err(self.error(SyntaxErrorReason::PathVariable));
        }
        let Token::Variable(name) = &mut self.token else {
            return Err(self.unexpected("a variable"));
        };
        let variable = Variable::new(std::mem::take(name));
        self.take()?;
        Ok(variable)
    }
}
