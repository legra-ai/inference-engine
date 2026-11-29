mod source;
mod vocabulary;
use inference_engine::entailment::{SchemaFreeGroundEntailment, SchemaFreeGroundOutcome};
use oxigraph::store::Store;
use source::Graph;
use std::{io, path::PathBuf, sync::Arc};
use tokio::{fs, task};
use vocabulary::{FOREIGN, NEGATIVE, POSITIVE, SOURCE, Vocabulary};

pub struct DiskFixture {
    path: PathBuf,
}
type Decisions = (
    SchemaFreeGroundOutcome<u64>,
    SchemaFreeGroundOutcome<u64>,
    usize,
);
impl DiskFixture {
    pub async fn try_new(path: PathBuf) -> io::Result<Self> {
        fs::create_dir(&path).await?;
        let fixture = Self { path };
        fixture
            .write(|store, vocabulary| {
                // bounded: exactly five fixture quads, including two unselected facts.
                for (triple, graph) in [
                    ([4, 5, 6], SOURCE),
                    ([4, 5, 6], POSITIVE),
                    ([1, 2, 3], NEGATIVE),
                    ([1, 2, 3], FOREIGN),
                    ([2, 7, 1], FOREIGN),
                ] {
                    store
                        .insert(&vocabulary.quad(triple, graph)?)
                        .map_err(io::Error::other)?;
                }
                Ok(())
            })
            .await?;
        Ok(fixture)
    }
    async fn write(
        &self,
        change: impl FnOnce(&Store, &Vocabulary) -> io::Result<()> + Send + 'static,
    ) -> io::Result<()> {
        let path = self.path.clone();
        // Audited async boundary: all synchronous native open/write/flush/close I/O.
        task::spawn_blocking(move || {
            let store = Store::open(path).map_err(io::Error::other)?;
            change(&store, &Vocabulary::new())?;
            store.flush().map_err(io::Error::other)?;
            drop(store);
            Ok(())
        })
        .await
        .map_err(io::Error::other)?
    }
    pub async fn assert_content(&self, present: bool) -> io::Result<()> {
        self.write(move |store, vocabulary| {
            let quad = vocabulary.quad([1, 2, 3], SOURCE)?;
            if present {
                store.insert(&quad)
            } else {
                store.remove(&quad)
            }
            .map_err(io::Error::other)
        })
        .await
    }
    pub async fn check(&self, checker: &SchemaFreeGroundEntailment) -> io::Result<Decisions> {
        let path = self.path.clone();
        // No writer remains open. Selected graphs stay immutable across all scans.
        let store = task::spawn_blocking(move || Store::open_read_only(path))
            .await
            .map_err(io::Error::other)?
            .map_err(io::Error::other)?;
        let store = Arc::new(store);
        let vocabulary = Arc::new(Vocabulary::new());
        let result = async {
            let source = Graph::new(&store, &vocabulary, SOURCE)?;
            let negative = Graph::new(&store, &vocabulary, NEGATIVE)?;
            let positive = Graph::new(&store, &vocabulary, POSITIVE)?;
            let a = checker
                .check(&source, &negative, vocabulary.as_ref())
                .await
                .map_err(io::Error::other)?;
            let b = checker
                .check(&source, &positive, vocabulary.as_ref())
                .await
                .map_err(io::Error::other)?;
            let count_store = store.clone();
            let count = task::spawn_blocking(move || count_store.len())
                .await
                .map_err(io::Error::other)?
                .map_err(io::Error::other)?;
            Ok((a, b, count))
        }
        .await;
        // Close even on a failed check, after all graph/cursor handles have dropped.
        task::spawn_blocking(move || {
            assert_eq!(Arc::strong_count(&store), 1);
            drop(store);
        })
        .await
        .map_err(io::Error::other)?;
        result
    }
    pub async fn remove(self) -> io::Result<()> {
        fs::remove_dir_all(self.path).await
    }
}
