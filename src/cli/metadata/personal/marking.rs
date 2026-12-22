//! Whether the input marks a dataset as holding sensitive or personal data.
use crate::{
    cli::source::Store,
    reasoning::{ReasoningStore, TripleCursor, TripleSource},
};
use std::io;

/// A statement with one of these predicates marks its subject as sensitive.
const MARKS: [&str; 2] = [
    "https://ekgf.github.io/dprod/informationSensitivityClassification",
    "https://w3id.org/dpv#hasPersonalDataCategory",
];

/// Whether some graph of the input, data or earlier metadata, marks a dataset.
#[derive(Default)]
pub(in crate::cli) struct DatasetMarking {
    pub marked: bool,
}
impl DatasetMarking {
    pub async fn observe(&mut self, store: &mut Store) -> io::Result<()> {
        if self.marked {
            return Ok(());
        }
        for mark in MARKS {
            let predicate = store.resolve_iri(mark).await?;
            let mut rows = store
                .snapshot()
                .await?
                .scan([None, Some(predicate), None])
                .await?;
            if rows.next().await?.is_some() {
                self.marked = true;
                return Ok(());
            }
        }
        Ok(())
    }
}
