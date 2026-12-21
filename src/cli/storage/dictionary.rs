//! Assigns identifiers to term texts.
use super::{request::EncodedTerm, tables::Tables};
use crate::cli::id::{Id, TermClass};
use std::{collections::HashMap, io, str::FromStr};

/// Recently resolved terms kept in memory.
const RECENT_TERMS: usize = 16 * 1024;
/// Longest text worth keeping there; longer ones are mostly literals.
const RECENT_BYTES: usize = 128;

pub(super) struct Dictionary {
    next: u64,
    // bounded: RECENT_TERMS texts of at most RECENT_BYTES bytes.
    recent: HashMap<Box<str>, Id>,
}
impl Dictionary {
    pub fn new() -> Self {
        Self {
            next: 1,
            recent: HashMap::new(),
        }
    }
    pub fn resolve(&mut self, tables: &mut Tables<'_>, term: &EncodedTerm) -> io::Result<Id> {
        if let Some(id) = self.recent.get(term.text.as_str()) {
            return Ok(*id);
        }
        let id = match tables.identifier(&term.text)? {
            Some(id) => id,
            None => {
                let id = Id::new(self.next, term.class)
                    .ok_or_else(|| io::Error::other("term identifier overflow"))?;
                self.next += 1;
                tables.define(id, &term.text)?;
                id
            }
        };
        if term.text.len() <= RECENT_BYTES {
            if self.recent.len() == RECENT_TERMS {
                self.recent.clear();
            }
            self.recent.insert(term.text.as_str().into(), id);
        }
        Ok(id)
    }
    /// The components of a triple term, as dictionary entries of their own.
    pub fn components(&mut self, tables: &mut Tables<'_>, id: Id) -> io::Result<[Id; 3]> {
        if let Some(components) = tables.components(id)? {
            return Ok(components);
        }
        let malformed = || io::Error::other("scratch triple term is malformed");
        if id.class() != TermClass::Triple {
            return Err(malformed());
        }
        let text = tables.text(id)?;
        let oxrdf::Term::Triple(triple) = oxrdf::Term::from_str(&text).map_err(io::Error::other)?
        else {
            return Err(malformed());
        };
        let terms: [oxrdf::Term; 3] = [
            triple.subject.into(),
            triple.predicate.into(),
            triple.object,
        ];
        let mut components = [Id::MIN; 3];
        for (component, term) in components.iter_mut().zip(terms) {
            // bounded: one component, shorter than its capped triple term.
            *component = self.resolve(tables, &EncodedTerm::new(&term, text.len())?)?;
        }
        tables.define_components(id, components)?;
        Ok(components)
    }
}
