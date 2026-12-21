//! Structural and literal access to the terms in scratch storage.
use super::db::{self, Id, Shared, State, Work};
use crate::{
    entailment::EntailmentTerms,
    reasoning::{LiteralReader, LiteralTermAccess, Rdf12ContainerAccess},
};
use iri_rfc3987::Iri;
use rdf_reasoning::Rdf12ContainerProperty;
use rdf_structural_model::{BaseDirection, LanguageTag, Literal, LiteralMetadata};
use std::{io, num::NonZeroU32, str::FromStr, sync::Arc};

const CONTAINER_PREFIX: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#_";

/// Reads one capped term at a time; nothing is cached.
pub(super) struct Terms {
    pub state: Shared,
    pub work: Arc<Work>,
}
impl Terms {
    async fn read(&self, term: Id) -> io::Result<(u8, String)> {
        self.work.step()?;
        db::access(&self.state, move |s| s.term(term.0)).await
    }
}

fn parse(text: &str) -> io::Result<oxrdf::Term> {
    oxrdf::Term::from_str(text).map_err(io::Error::other)
}
impl State {
    // The components of a triple term, as identical dictionary entries.
    fn components(&mut self, id: u64) -> io::Result<Option<[Id; 3]>> {
        let (kind, text) = self.term(id)?;
        if kind != 4 {
            return Ok(None);
        }
        let oxrdf::Term::Triple(triple) = parse(&text)? else {
            return Err(io::Error::other("scratch triple term is malformed"));
        };
        let components: [oxrdf::Term; 3] = [
            triple.subject.into(),
            triple.predicate.into(),
            triple.object,
        ];
        let mut ids = [Id(0); 3];
        for (id, term) in ids.iter_mut().zip(components) {
            // bounded: one component, shorter than its capped triple term.
            let (kind, text) = super::input::encode(&term, text.len())?;
            self.add_bytes(text.len())?;
            *id = self.resolve(&text, kind)?;
        }
        Ok(Some(ids))
    }
}
impl EntailmentTerms for Terms {
    type Term = Id;
    type Error = io::Error;
    async fn is_blank(&self, term: &Id) -> io::Result<bool> {
        Ok(self.read(*term).await?.0 == 2)
    }
    async fn triple_term(&self, term: &Id) -> io::Result<Option<[Id; 3]>> {
        self.work.step()?;
        let id = term.0;
        db::access(&self.state, move |s| s.components(id)).await
    }
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// One literal, held whole: the CLI caps each term before storing it.
pub(super) struct Reader {
    literal: Literal<String>,
    offset: usize,
}
impl Reader {
    fn new(literal: &oxrdf::Literal) -> io::Result<Self> {
        let lexical = literal.value();
        let literal = if let Some(language) = literal.language() {
            let tag = LanguageTag::try_new(language.to_owned()).map_err(io::Error::other)?;
            match literal.direction() {
                None => Literal::language_tagged(lexical, tag),
                Some(direction) => Literal::directional(
                    lexical,
                    tag,
                    match direction {
                        oxrdf::BaseDirection::Ltr => BaseDirection::Ltr,
                        oxrdf::BaseDirection::Rtl => BaseDirection::Rtl,
                    },
                ),
            }
        } else {
            let datatype = Iri::parse_owned(literal.datatype().as_str().to_owned())
                .map_err(|(error, _)| io::Error::other(error))?;
            Literal::typed(lexical, datatype).map_err(io::Error::other)?
        };
        Ok(Self { literal, offset: 0 })
    }
}
impl LiteralReader for Reader {
    type Error = io::Error;
    fn metadata(&self) -> LiteralMetadata<&str> {
        self.literal.metadata().as_ref()
    }
    async fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let rest = &self.literal.lexical().as_bytes()[self.offset..];
        let count = rest.len().min(output.len());
        output[..count].copy_from_slice(&rest[..count]);
        self.offset += count;
        Ok(count)
    }
    fn is_cancelled(&self) -> bool {
        false
    }
}
impl LiteralTermAccess for Terms {
    type Reader<'a> = Reader;
    async fn open_literal(&self, term: &Id) -> io::Result<Option<Reader>> {
        let (kind, text) = self.read(*term).await?;
        if kind != 3 {
            return Ok(None);
        }
        let oxrdf::Term::Literal(literal) = parse(&text)? else {
            return Err(io::Error::other("scratch literal is malformed"));
        };
        Reader::new(&literal).map(Some)
    }
}
impl Rdf12ContainerAccess for Terms {
    type ContainerIri<'a> = String;
    async fn container_property(
        &self,
        term: &Id,
        maximum_iri_bytes: NonZeroU32,
    ) -> io::Result<Option<Rdf12ContainerProperty<String>>> {
        let (kind, text) = self.read(*term).await?;
        if kind != 1 {
            return Ok(None);
        }
        let iri = text
            .strip_prefix('<')
            .and_then(|text| text.strip_suffix('>'))
            .ok_or_else(|| io::Error::other("scratch IRI is malformed"))?;
        if !iri.starts_with(CONTAINER_PREFIX) {
            return Ok(None);
        }
        if iri.len() > maximum_iri_bytes.get() as usize {
            return Err(io::Error::other("container IRI byte limit exceeded"));
        }
        Ok(Rdf12ContainerProperty::try_new(iri.to_owned()).ok())
    }
}
