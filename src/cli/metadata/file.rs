//! A regular input file: its name, time of change, Git origin and, when asked
//! for, its path.
use super::{
    describe::Statements,
    git::{GitBlobHasher, GitBlobId, GitOrigin},
    place::{LocalPath, PathRecording, RecordedLocation},
    timestamp::Timestamp,
    vocab::{dcat, dcterms, raw},
};
use oxrdf::{Literal, NamedNode, vocab::rdf};
use std::{io, path::Path};

/// What is known about a file before and after it is read.
pub(in crate::cli) struct SourceFile {
    path: LocalPath,
    name: String,
    len: u64,
    modified: Option<Timestamp>,
    git: Option<GitOrigin>,
    recording: Option<PathRecording>,
    /// The blob of the bytes that were parsed.
    read: Option<GitBlobId>,
}
impl SourceFile {
    /// The file at `path`, or none for a pipe or device.
    pub fn open(path: &Path, recording: Option<PathRecording>) -> io::Result<Option<Self>> {
        let metadata = std::fs::metadata(path)?;
        if !metadata.is_file() {
            return Ok(None);
        }
        let path = LocalPath::canonical(path)?;
        let Some(name) = path.name() else {
            return Ok(None);
        };
        Ok(Some(Self {
            git: GitOrigin::discover(&path),
            path,
            name,
            len: metadata.len(),
            modified: metadata.modified().ok().map(Timestamp::from),
            recording,
            read: None,
        }))
    }
    /// Hashes the bytes as they are parsed, when they are compared with Git.
    pub(super) fn hasher(&self) -> Option<GitBlobHasher> {
        self.git.as_ref().map(|git| git.hasher(self.len))
    }
    /// Record what was parsed.
    pub(super) fn finish(&mut self, read: Option<GitBlobHasher>) -> io::Result<()> {
        let Some(read) = read else {
            return Ok(());
        };
        let Some(blob) = read.finish() else {
            return Err(io::Error::other(format!(
                "{} changed size while it was read",
                self.name
            )));
        };
        self.read = Some(blob);
        Ok(())
    }
    pub fn describe(&self, input: &NamedNode, out: &mut Statements<'_, '_>) -> io::Result<()> {
        out.state(input, rdf::TYPE, raw::FILE)?;
        let name = Literal::new_simple_literal(self.name.as_str());
        out.state(input, raw::FILE_NAME, name.clone())?;
        out.state(input, dcterms::TITLE, name)?;
        if let Some(modified) = self.modified {
            out.state(input, dcterms::MODIFIED, modified.literal())?;
        }
        if let (Some(git), Some(blob)) = (&self.git, self.read) {
            if git.is_recorded(self.recording) {
                git.describe(input, blob, out)?;
            }
            if let Some(url) = git.download_url(blob)? {
                out.state(input, dcat::DOWNLOAD_URL, url.iri()?)?;
            }
        }
        if let Some(recording) = self.recording {
            RecordedLocation::new(&self.path, recording)?.describe(input, out)?;
        }
        Ok(())
    }
}
