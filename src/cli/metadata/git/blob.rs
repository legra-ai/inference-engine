//! Git blob ids, computed over the bytes that are read.
use gix::{ObjectId, hash::Kind};
use std::{
    fmt,
    fs::File,
    io::{self, Read},
    path::Path,
};

/// The id that Git gives to a file with certain contents.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::cli::metadata) struct GitBlobId(ObjectId);
impl GitBlobId {
    pub fn new(id: ObjectId) -> Self {
        Self(id)
    }
    /// The id of the file's contents now, read to the end in pieces.
    pub fn of_file(path: &Path, kind: Kind, len: u64) -> io::Result<Option<Self>> {
        let mut hasher = GitBlobHasher::new(kind, len);
        let mut file = File::open(path)?;
        // bounded: one read buffer.
        let mut buffer = vec![0; 64 * 1024];
        loop {
            match file.read(&mut buffer) {
                Ok(0) => return Ok(hasher.finish()),
                Ok(n) => hasher.update(&buffer[..n]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }
}
impl fmt::Display for GitBlobId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Hashes `blob <len>\0` and then the contents, which must have `len` bytes.
pub(in crate::cli::metadata) struct GitBlobHasher {
    hasher: gix::hash::Hasher,
    expected: u64,
    seen: u64,
}
impl GitBlobHasher {
    pub fn new(kind: Kind, expected: u64) -> Self {
        let mut hasher = gix::hash::hasher(kind);
        hasher.update(format!("blob {expected}\0").as_bytes());
        Self {
            hasher,
            expected,
            seen: 0,
        }
    }
    pub fn update(&mut self, bytes: &[u8]) {
        self.hasher.update(bytes);
        self.seen += bytes.len() as u64;
    }
    /// The id, unless the file changed size while it was read.
    pub fn finish(self) -> Option<GitBlobId> {
        if self.seen != self.expected {
            return None;
        }
        self.hasher.try_finalize().ok().map(GitBlobId)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_id_is_that_of_git_hash_object() {
        let mut hasher = GitBlobHasher::new(Kind::Sha1, 6);
        hasher.update(b"hello\n");
        let id = hasher.finish().unwrap();
        assert_eq!(id.to_string(), "ce013625030ba8dba906f756967f9e9ca394464a");
        let mut short = GitBlobHasher::new(Kind::Sha1, 7);
        short.update(b"hello\n");
        assert_eq!(short.finish(), None);
    }
}
