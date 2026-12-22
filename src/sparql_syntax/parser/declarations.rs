use super::Parser;
use crate::sparql_syntax::SyntaxError;
use crate::sparql_syntax::token::Token;
use iri_rfc3987::Iri;

impl Parser<'_> {
    /// Read a `BASE` or `PREFIX` declaration, if one starts here.
    pub fn accept_declaration(&mut self) -> Result<bool, SyntaxError> {
        if self.accept_word("BASE")? {
            let position = self.position();
            let base = self.iri_reference()?;
            let set = self.prologue.set_base(&base);
            set.map_err(|reason| SyntaxError::new(position, reason))?;
            return Ok(true);
        }
        if !self.accept_word("PREFIX")? {
            return Ok(false);
        }
        let prefix = match &self.token {
            Token::PrefixedName { prefix, local } if local.is_empty() => prefix.clone(),
            _ => return Err(self.unexpected("a prefix that ends with \":\"")),
        };
        self.take()?;
        let namespace = self.iri_reference()?;
        self.prologue.declare(prefix, namespace);
        Ok(true)
    }
    /// Read a `VERSION` declaration, if one starts here.
    pub fn accept_version(&mut self) -> Result<Option<String>, SyntaxError> {
        if !self.accept_word("VERSION")? {
            return Ok(None);
        }
        match &self.token {
            Token::String { value, long: false } => {
                let version = value.clone();
                self.take()?;
                Ok(Some(version))
            }
            _ => Err(self.unexpected("a version, such as \"1.2\"")),
        }
    }
    fn iri_reference(&mut self) -> Result<Iri<String>, SyntaxError> {
        if matches!(self.token, Token::Iri(_)) {
            self.iri()
        } else {
            Err(self.unexpected("an IRI in angle brackets"))
        }
    }
    /// An IRI, in angle brackets or with a prefix.
    pub fn iri(&mut self) -> Result<Iri<String>, SyntaxError> {
        let position = self.position();
        let iri = match &mut self.token {
            Token::Iri(reference) => self.prologue.resolve(std::mem::take(reference)),
            Token::PrefixedName { prefix, local } => self.prologue.expand(prefix, local),
            _ => return Err(self.unexpected("an IRI")),
        };
        let iri = iri.map_err(|reason| SyntaxError::new(position, reason))?;
        self.take()?;
        Ok(iri)
    }
    /// The base at this place, for a part of the tree that keeps it.
    pub(super) fn current_base(&mut self) -> Result<Option<Iri<String>>, SyntaxError> {
        let Some(base) = self.prologue.base().cloned() else {
            return Ok(None);
        };
        self.charge(base.as_str().len())?;
        Ok(Some(base))
    }
}
