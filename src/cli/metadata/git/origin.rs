//! Which repository, commit and path a local file is at.
use super::{
    blob::{GitBlobHasher, GitBlobId},
    forge::ForgeUrl,
    remote::GitRemote,
};
use crate::cli::metadata::{
    describe::Statements,
    place::{LocalPath, PathRecording},
    vocab::raw,
};
use gix::{ObjectId, hash::Kind, remote::Direction};
use oxrdf::{Literal, NamedNode};
use std::io;

/// The work tree that a file is in, as of its `HEAD` commit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::cli::metadata) struct GitOrigin {
    remote: Option<GitRemote>,
    commit: ObjectId,
    /// Relative to the work tree, `/`-separated.
    path: String,
    /// The blob of the path in `HEAD`; none when it is untracked.
    head: Option<GitBlobId>,
}
impl GitOrigin {
    /// Best effort: a file outside a work tree, or in one without commits, has
    /// no Git origin.
    pub fn discover(file: &LocalPath) -> Option<Self> {
        Self::try_discover(file).ok().flatten()
    }
    fn try_discover(file: &LocalPath) -> anyhow::Result<Option<Self>> {
        let Some(dir) = file.as_path().parent() else {
            return Ok(None);
        };
        let repo = gix::discover(dir)?;
        let Some(workdir) = repo.workdir() else {
            return Ok(None);
        };
        let workdir = workdir.canonicalize()?;
        let Ok(relative) = file.as_path().strip_prefix(&workdir) else {
            return Ok(None);
        };
        let path = relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let commit = repo.head_commit()?;
        let head = commit.tree()?.lookup_entry_by_path(relative)?;
        let head = head.map(|entry| GitBlobId::new(entry.object_id()));
        let remote = repo
            .find_default_remote(Direction::Fetch)
            .and_then(Result::ok)
            .and_then(|remote| remote.url(Direction::Fetch).and_then(GitRemote::new));
        Ok(Some(Self {
            remote,
            commit: commit.id,
            path,
            head,
        }))
    }
    /// Hashes the bytes as they are read, to compare them with `HEAD`.
    pub fn hasher(&self, len: u64) -> GitBlobHasher {
        GitBlobHasher::new(self.kind(), len)
    }
    pub fn kind(&self) -> Kind {
        self.commit.kind()
    }
    pub fn is_modified(&self, blob: GitBlobId) -> bool {
        self.head != Some(blob)
    }
    /// Whether the origin is stated: with a remote that others can reach, or
    /// when the full path is recorded anyway.
    pub fn is_recorded(&self, recording: Option<PathRecording>) -> bool {
        self.remote.as_ref().is_some_and(GitRemote::is_usable)
            || recording == Some(PathRecording::Full)
    }
    /// The forge URL of the file as `HEAD` has it, if the bytes are those.
    pub fn download_url(&self, blob: GitBlobId) -> io::Result<Option<ForgeUrl>> {
        if self.is_modified(blob) {
            return Ok(None);
        }
        let Some(forge) = self.remote.as_ref().and_then(GitRemote::forge) else {
            return Ok(None);
        };
        forge
            .download_url(&self.commit.to_string(), &self.path)
            .map(Some)
    }
    /// The forge URL that the file would have if it is unmodified.
    pub fn may_have_download_url(&self) -> bool {
        self.head.is_some() && self.remote.as_ref().and_then(GitRemote::forge).is_some()
    }
    pub fn describe(
        &self,
        input: &NamedNode,
        blob: GitBlobId,
        out: &mut Statements<'_, '_>,
    ) -> io::Result<()> {
        if let Some(remote) = &self.remote {
            remote.describe(input, out)?;
        }
        let text = Literal::new_simple_literal;
        out.state(input, raw::GIT_COMMIT, text(self.commit.to_string()))?;
        out.state(input, raw::GIT_PATH, text(self.path.clone()))?;
        out.state(
            input,
            raw::GIT_MODIFIED,
            Literal::from(self.is_modified(blob)),
        )?;
        out.state(input, raw::GIT_BLOB, text(blob.to_string()))
    }
}
