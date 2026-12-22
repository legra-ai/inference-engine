use super::{SyntaxErrorReason, SyntaxLimits};
use iri_rfc3987::{Iri, IriRef};
use std::collections::HashMap;

/// How to read a text.
#[derive(Clone, Debug, Default)]
pub struct ParseOptions {
    /// Where the text comes from, for the relative IRIs in it. A `BASE` declaration
    /// replaces it.
    pub base: Option<Iri<String>>,
    /// Bounds on the text.
    pub limits: SyntaxLimits,
}

/// What the declarations so far say about IRIs.
#[derive(Debug)]
pub(super) struct Prologue {
    base: Option<Iri<String>>,
    // bounded: one per declaration in a text of limited length.
    prefixes: HashMap<String, Iri<String>>,
    /// How many more bytes of terms there can be.
    remaining: usize,
    limit: usize,
}
impl Prologue {
    pub fn new(options: &ParseOptions) -> Result<Self, SyntaxErrorReason> {
        let limit = options.limits.term_bytes();
        let mut prologue = Self {
            base: None,
            prefixes: HashMap::new(),
            remaining: limit,
            limit,
        };
        if let Some(base) = &options.base {
            prologue.set_base(base)?;
        }
        Ok(prologue)
    }
    pub const fn base(&self) -> Option<&Iri<String>> {
        self.base.as_ref()
    }
    /// A base has no fragment (RFC 3986, section 5.1).
    pub fn set_base(&mut self, base: &Iri<String>) -> Result<(), SyntaxErrorReason> {
        let text = base.as_str();
        let end = text.find('#').unwrap_or(text.len());
        self.base = Some(Self::checked(text[..end].to_owned())?);
        Ok(())
    }
    pub fn declare(&mut self, prefix: String, namespace: Iri<String>) {
        self.prefixes.insert(prefix, namespace);
    }
    /// The complete IRI for a reference in angle brackets.
    pub fn resolve(&mut self, reference: String) -> Result<Iri<String>, SyntaxErrorReason> {
        let parsed = match IriRef::parse_owned(reference) {
            Ok(parsed) => parsed,
            Err((problem, iri)) => {
                let problem = problem.to_string();
                return Err(SyntaxErrorReason::InvalidIri { iri, problem });
            }
        };
        if parsed.has_scheme() {
            self.charge(parsed.as_str().len())?;
            return Self::checked(parsed.into_string());
        }
        let Some(base) = &self.base else {
            return Err(SyntaxErrorReason::MissingBase(parsed.into_string()));
        };
        let length = base.as_str().len() + parsed.as_str().len();
        if length > self.remaining {
            return Err(SyntaxErrorReason::TermsTooLong { limit: self.limit });
        }
        let resolved = parsed.resolve_against(base);
        self.charge(length)?;
        resolved.map_err(|problem| SyntaxErrorReason::InvalidIri {
            iri: parsed.into_string(),
            problem: problem.to_string(),
        })
    }
    /// The IRI that a prefixed name stands for.
    pub fn expand(&mut self, prefix: &str, local: &str) -> Result<Iri<String>, SyntaxErrorReason> {
        let Some(namespace) = self.prefixes.get(prefix) else {
            return Err(SyntaxErrorReason::UndeclaredPrefix(prefix.to_owned()));
        };
        let length = namespace.as_str().len() + local.len();
        let Some(remaining) = self.remaining.checked_sub(length) else {
            return Err(SyntaxErrorReason::TermsTooLong { limit: self.limit });
        };
        let iri = [namespace.as_str(), local].concat();
        self.remaining = remaining;
        Self::checked(iri)
    }
    /// Count bytes of a term that the tree gets.
    pub fn charge(&mut self, length: usize) -> Result<(), SyntaxErrorReason> {
        match self.remaining.checked_sub(length) {
            Some(remaining) => {
                self.remaining = remaining;
                Ok(())
            }
            None => Err(SyntaxErrorReason::TermsTooLong { limit: self.limit }),
        }
    }
    fn checked(iri: String) -> Result<Iri<String>, SyntaxErrorReason> {
        Iri::parse_owned(iri).map_err(|(problem, iri)| SyntaxErrorReason::InvalidIri {
            iri,
            problem: problem.to_string(),
        })
    }
}
