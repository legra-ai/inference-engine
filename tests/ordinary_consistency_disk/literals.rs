//! Persisted selected graphs and independently streamed, persisted literal payloads.
use super::*;
use inference_engine::{
    entailment::{EntailmentTerms, IriTermAccess},
    reasoning::{LiteralReader, LiteralTermAccess, Rdf12SourceDiagnostic},
};
use rdf_structural_model::{Literal, LiteralMetadata};
use std::{
    fs::File,
    io::Read,
    sync::atomic::{AtomicBool, Ordering},
};

struct Access<'a> {
    terms: &'a source_support::Access,
    directory: &'a Path,
    cancel: Arc<AtomicBool>,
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
struct Reader {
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
async fn literal(directory: &Path, key: u64, payload: &[u8]) {
    assert!(payload.len() <= 64); // bounded fixture values; production readers supply their own limits.
    let metadata = serde_json::to_vec(Literal::string("").metadata()).unwrap();
    assert!(metadata.len() <= 4096);
    fs::write(directory.join(format!("{key}.json")), metadata)
        .await
        .unwrap();
    fs::write(directory.join(format!("{key}.literal")), payload)
        .await
        .unwrap();
}

#[tokio::test]
async fn selected_persisted_literals_preserve_frozen_scope_and_reopen() {
    let path = std::env::temp_dir().join(format!("inference-literal-model-{}", std::process::id()));
    fs::create_dir(&path).await.unwrap();
    let mut f = source_support::Fixture::new();
    let a = f.iri("urn:disk-literal:a");
    let p = f.iri("urn:disk-literal:p");
    // The term fixture supplies bounded IDs/metadata classification, not lexical storage.
    let good = f.literal("");
    let bad = f.literal("");
    literal(&path, good, b"valid").await;
    literal(&path, bad, b"\0").await;
    let access = Access {
        terms: &f.access,
        directory: &path,
        cancel: f.store.inner.cancel_signal.as_ref().unwrap().clone(),
    };
    let db = Database::open(&path.join("db")).await;
    db.row(SELECTED, [a, p, good], true).await;
    db.row(FOREIGN, [a, p, bad], true).await;
    let frozen = db.snapshot(1).await;
    let Rdfs12SchemaConsistencyOutcome::Consistent(report) = checker()
        .check_consistency(&frozen, &access, 5)
        .await
        .unwrap()
    else {
        panic!("selected valid payload");
    };
    assert_eq!((report.literal_occurrences, report.lexical_bytes), (1, 5));

    db.row(SELECTED, [a, p, bad], true).await;
    assert!(matches!(
        checker()
            .check_consistency(&frozen, &access, 5)
            .await
            .unwrap(),
        Rdfs12SchemaConsistencyOutcome::Consistent(_)
    ));
    let fresh = graph::Graph::new(&db.0, graph::name(SELECTED));
    let Rdfs12SchemaConsistencyOutcome::Inconsistent {
        diagnostic: Rdf12SourceDiagnostic::IllTypedLiteral { occurrence, .. },
        ..
    } = checker()
        .check_consistency(&fresh, &access, 6)
        .await
        .unwrap()
    else {
        panic!("selected ill-typed payload must be observed");
    };
    assert_eq!(occurrence.literal, bad);
    drop(fresh);
    drop(frozen);
    db.row(SELECTED, [a, p, bad], false).await;
    db.close().await;

    let db = Database::open(&path.join("db")).await;
    let selected = graph::Graph::new(&db.0, graph::name(SELECTED));
    assert!(matches!(
        checker()
            .check_consistency(&selected, &access, 5)
            .await
            .unwrap(),
        Rdfs12SchemaConsistencyOutcome::Consistent(_)
    ));
    drop(selected);
    // Missing persisted payloads are hard I/O failures after reopening, not consistency.
    fs::remove_file(path.join(format!("{good}.literal")))
        .await
        .unwrap();
    let selected = graph::Graph::new(&db.0, graph::name(SELECTED));
    assert!(
        checker()
            .check_consistency(&selected, &access, 5)
            .await
            .is_err()
    );
    drop(selected);
    // A malformed persisted descriptor also fails before opening the lexical payload.
    fs::write(path.join(format!("{good}.literal")), b"valid")
        .await
        .unwrap();
    fs::write(path.join(format!("{good}.json")), b"{")
        .await
        .unwrap();
    let selected = graph::Graph::new(&db.0, graph::name(SELECTED));
    assert!(
        checker()
            .check_consistency(&selected, &access, 5)
            .await
            .is_err()
    );
    drop(selected);
    db.close().await;
    fs::remove_dir_all(path).await.unwrap();
}
