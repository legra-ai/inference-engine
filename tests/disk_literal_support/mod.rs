//! Persisted selected graphs and independently streamed, persisted literal payloads.
use crate::source_support;
use inference_engine::{
    entailment::{EntailmentTerms, IriTermAccess},
    reasoning::{LiteralReader, LiteralTermAccess, Rdf12ContainerAccess},
};
use rdf_reasoning::Rdf12ContainerProperty;
use rdf_structural_model::LiteralMetadata;
use std::{
    fs::File,
    io::Read,
    sync::atomic::{AtomicBool, Ordering},
};
use std::{io, num::NonZeroU32, path::Path, sync::Arc};
use tokio::task;

pub struct Access<'a> {
    pub terms: &'a source_support::Access,
    pub directory: &'a Path,
    pub cancel: Arc<AtomicBool>,
}
impl EntailmentTerms for Access<'_> {
    type Term = u64;
    type Error = io::Error;
    async fn is_blank(&self, key: &u64) -> io::Result<bool> {
        self.terms.is_blank(key).await
    }
    async fn triple_term(&self, key: &u64) -> io::Result<Option<[u64; 3]>> {
        self.terms.triple_term(key).await
    }
    fn is_cancelled(&self) -> bool {
        self.terms.is_cancelled()
    }
}
impl IriTermAccess for Access<'_> {
    type Iri<'a>
        = Arc<str>
    where
        Self: 'a;
    async fn iri<'a>(&'a self, key: &'a u64, maximum: NonZeroU32) -> io::Result<Option<Arc<str>>> {
        self.terms.iri(key, maximum).await
    }
}
pub struct Reader {
    metadata: LiteralMetadata,
    file: Option<File>,
    cancel: Arc<AtomicBool>,
}
impl LiteralReader for Reader {
    type Error = io::Error;
    fn metadata(&self) -> LiteralMetadata<&str> {
        self.metadata.as_ref()
    }
    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    async fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let mut file = self.file.take().expect("failed readers are discarded");
        let capacity = output.len().min(4096);
        // Audited async boundary: one fixed-size regular-file read, never a whole value.
        let (file, buffer, size) = task::spawn_blocking(move || {
            let mut buffer = [0_u8; 4096];
            let size = file.read(&mut buffer[..capacity])?;
            Ok::<_, io::Error>((file, buffer, size))
        })
        .await
        .map_err(io::Error::other)??;
        output[..size].copy_from_slice(&buffer[..size]);
        self.file = Some(file);
        Ok(size)
    }
}
impl LiteralTermAccess for Access<'_> {
    type Reader<'a>
        = Reader
    where
        Self: 'a;
    async fn open_literal(&self, key: &u64) -> io::Result<Option<Reader>> {
        if self.terms.open_literal(key).await?.is_none() {
            return Ok(None);
        }
        let metadata_path = self.directory.join(format!("{key}.json"));
        let payload_path = self.directory.join(format!("{key}.literal"));
        let cancel = self.cancel.clone();
        // Audited async boundary: metadata is capped before decode; payload is only opened.
        task::spawn_blocking(move || {
            let mut bytes = Vec::with_capacity(4097); // bounded metadata plus one refusal byte.
            File::open(metadata_path)?
                .take(4097)
                .read_to_end(&mut bytes)?;
            if bytes.len() > 4096 {
                return Err(io::Error::other("metadata byte cap"));
            }
            let metadata = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
            Ok(Some(Reader {
                metadata,
                file: Some(File::open(payload_path)?),
                cancel,
            }))
        })
        .await
        .map_err(io::Error::other)?
    }
}
impl Rdf12ContainerAccess for Access<'_> {
    type ContainerIri<'a>
        = Arc<str>
    where
        Self: 'a;
    async fn container_property<'a>(
        &'a self,
        key: &u64,
        maximum: NonZeroU32,
    ) -> io::Result<Option<Rdf12ContainerProperty<Arc<str>>>> {
        self.terms.container_property(key, maximum).await
    }
}
