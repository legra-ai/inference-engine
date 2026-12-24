//! The base of one document.
use super::{option::BaseIri, root::InputRoot};
use crate::cli::metadata::{LocalPath, PathRecording};
use iri_rfc3987::Iri;
use rdf_turtle_codec::{DocumentPosition, ReadError};
use std::{io, path::Path};

/// A base IRI, or none for stdin without `--base`.
pub(in crate::cli) struct DocumentBase {
    iri: Option<String>,
}
impl DocumentBase {
    /// The base of stdin: `--base` exactly, or none.
    pub fn stdin(base: Option<&BaseIri>) -> Self {
        Self {
            iri: base.map(|base| base.as_str().to_owned()),
        }
    }
    /// The base of the file at `path`. Below `--base`, or `file:///`, it is the
    /// path below the root of all file inputs, so that it names no folder above
    /// them. Only a recorded full path makes the absolute path the base.
    pub fn of(
        path: &Path,
        root: &InputRoot,
        base: Option<&BaseIri>,
        recording: Option<PathRecording>,
    ) -> io::Result<Self> {
        let iri = match (base, recording) {
            (Some(base), _) => root.base_of(path, base)?,
            (None, Some(PathRecording::Full)) => {
                LocalPath::canonical(path)?.iri()?.as_str().to_owned()
            }
            (None, _) => root.base_of(path, &BaseIri::file_root())?,
        };
        Ok(Self { iri: Some(iri) })
    }
    /// As an IRI.
    pub fn parsed(&self) -> anyhow::Result<Option<Iri<String>>> {
        let iri = self.iri.clone().map(Iri::parse_owned).transpose();
        iri.map_err(|(error, iri)| anyhow::anyhow!("{iri:?} is no base IRI: {error}"))
    }
    /// Say where a document is wrong, and how a relative IRI on stdin can resolve.
    pub fn explain(&self, error: ReadError, position: Option<DocumentPosition>) -> anyhow::Error {
        let place = position.map_or_else(String::new, |place| format!("line {}: ", place.line()));
        if self.iri.is_none() && matches!(error, ReadError::RelativeIri { .. }) {
            return anyhow::anyhow!(
                "{place}{error}\nstdin has a relative IRI and no base IRI to resolve it against; \
                 --base <IRI> gives it one."
            );
        }
        match error {
            // The source says what went wrong with it.
            ReadError::Io(error) => error.into(),
            error => anyhow::anyhow!("{place}{error}"),
        }
    }
}
