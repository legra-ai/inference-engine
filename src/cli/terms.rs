//! Structural and literal access to the terms in scratch storage.
use super::{
    id::{Id, TermClass},
    storage::Handle,
    work::Work,
};
use crate::{
    entailment::EntailmentTerms,
    reasoning::{LiteralReader, LiteralTermAccess, Rdf12ContainerAccess},
};
use iri_rfc3987::Iri;
use rdf_reasoning::{Rdf12ContainerProperty, RdfMappedDatatypeSet};
use rdf_structural_model::{BaseDirection, LanguageTag, Literal, LiteralMetadata};
use std::{io, num::NonZeroU32, str::FromStr, sync::Arc};

/// Reads one capped term at a time; nothing is cached.
///
/// Questions about what a term is are answered from its identifier.
pub(super) struct Terms {
    pub storage: Handle,
    pub work: Arc<Work>,
}
impl Terms {
    async fn text(&self, term: Id) -> io::Result<String> {
        self.work.step()?;
        self.storage.text(term).await
    }
}
impl EntailmentTerms for Terms {
    type Term = Id;
    type Error = io::Error;
    async fn is_blank(&self, term: &Id) -> io::Result<bool> {
        Ok(matches!(
            term.class(),
            TermClass::Blank | TermClass::Witness
        ))
    }
    async fn triple_term(&self, term: &Id) -> io::Result<Option<[Id; 3]>> {
        if term.class() != TermClass::Triple {
            return Ok(None);
        }
        self.work.step()?;
        self.storage.components(*term).await.map(Some)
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
        if !matches!(term.class(), TermClass::Literal(_)) {
            return Ok(None);
        }
        let text = self.text(*term).await?;
        let oxrdf::Term::Literal(literal) =
            oxrdf::Term::from_str(&text).map_err(io::Error::other)?
        else {
            return Err(io::Error::other("scratch literal is malformed"));
        };
        Reader::new(&literal).map(Some)
    }
    async fn has_datatype_in(
        &self,
        term: &Id,
        datatypes: RdfMappedDatatypeSet,
    ) -> io::Result<bool> {
        Ok(
            matches!(term.class(), TermClass::Literal(Some(datatype)) if datatypes.contains(datatype)),
        )
    }
}
impl Rdf12ContainerAccess for Terms {
    type ContainerIri<'a> = String;
    async fn container_property(
        &self,
        term: &Id,
        maximum_iri_bytes: NonZeroU32,
    ) -> io::Result<Option<Rdf12ContainerProperty<String>>> {
        if term.class() != TermClass::ContainerIri {
            return Ok(None);
        }
        let text = self.text(*term).await?;
        let iri = text
            .strip_prefix('<')
            .and_then(|text| text.strip_suffix('>'))
            .ok_or_else(|| io::Error::other("scratch IRI is malformed"))?;
        if iri.len() > maximum_iri_bytes.get() as usize {
            return Err(io::Error::other("container IRI byte limit exceeded"));
        }
        Ok(Rdf12ContainerProperty::try_new(iri.to_owned()).ok())
    }
}
