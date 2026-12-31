//! Structural and literal access to the terms in scratch storage.
use super::{
    Limit,
    id::{Id, TermClass},
    store::Handle,
    work::Work,
};
use crate::{
    entailment::EntailmentTerms,
    reasoning::{LiteralReader, LiteralTermAccess, Rdf12ContainerAccess},
};
use rdf_reasoning::{Rdf12ContainerProperty, RdfMappedDatatypeSet};
use rdf_structural_model::{Literal, LiteralMetadata};
use std::{io, num::NonZeroU32, sync::Arc};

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

/// One literal, held whole: the store caps each term.
pub(super) struct Reader {
    literal: Literal<String>,
    offset: usize,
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
        if !term.class().is_literal() {
            return Ok(None);
        }
        let text = self.text(*term).await?;
        let literal = self.storage.syntax().owned_literal(&text)?;
        Ok(Some(Reader { literal, offset: 0 }))
    }
    async fn has_datatype_in(
        &self,
        term: &Id,
        datatypes: RdfMappedDatatypeSet,
    ) -> io::Result<bool> {
        let datatype = term.class().datatype();
        Ok(datatype.is_some_and(|datatype| datatypes.contains(datatype)))
    }
    async fn datatypes_of_value(&self, term: &Id) -> io::Result<Option<RdfMappedDatatypeSet>> {
        self.work.step()?;
        self.storage.datatypes_of_value(*term).await.map(Some)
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
            return Err(Limit::TermBytes.into());
        }
        Ok(Rdf12ContainerProperty::try_new(iri.to_owned()).ok())
    }
}
