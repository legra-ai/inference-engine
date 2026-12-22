//! The base IRI that relative IRIs of a Turtle or TriG input resolve against.
use super::metadata::{LocalPath, PathRecording, SourceFile};
use oxrdfio::{RdfParseError, RdfParser};
use std::{io, path::Path};

/// A base IRI, or none, and the file it is for.
pub(super) struct DocumentBase {
    iri: Option<String>,
    /// The file name, for messages. None for stdin.
    name: Option<String>,
}
impl DocumentBase {
    /// The base of stdin: none.
    pub fn stdin() -> Self {
        Self {
            iri: None,
            name: None,
        }
    }
    /// The base of the input at `path`. A local path is a base only when the
    /// output records it, so that no fact holds a path that the metadata hides.
    pub fn of(
        path: &Path,
        file: Option<&mut SourceFile>,
        recording: Option<PathRecording>,
    ) -> io::Result<Self> {
        let iri = match file {
            Some(file) => file.base_iri()?,
            None if recording == Some(PathRecording::Full) => {
                Some(LocalPath::canonical(path)?.iri()?.into_string())
            }
            None => None,
        };
        let name = path.file_name().unwrap_or(path.as_os_str());
        Ok(Self {
            iri,
            name: Some(name.to_string_lossy().into_owned()),
        })
    }
    pub fn apply(&self, parser: RdfParser) -> anyhow::Result<RdfParser> {
        match &self.iri {
            Some(iri) => Ok(parser.with_base_iri(iri.as_str())?),
            None => Ok(parser),
        }
    }
    /// Say how a relative IRI in a file without a base can resolve.
    pub fn explain(&self, error: RdfParseError) -> anyhow::Error {
        let relative = error.to_string().contains("No scheme found");
        match (&self.iri, &self.name) {
            (None, Some(name)) if relative => anyhow::anyhow!(
                "{error}\n{name} has a relative IRI and no base IRI to resolve it against. A file \
                 has one only at an unmodified commit of a GitHub, GitLab, Codeberg or Bitbucket \
                 clone. --record-paths resolves relative IRIs against the file's path, and \
                 records that path in the output."
            ),
            _ => error.into(),
        }
    }
}
