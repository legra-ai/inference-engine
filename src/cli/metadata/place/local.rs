//! The canonical path of a local file.
use oxrdf::NamedNode;
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::{
    borrow::Cow,
    fmt, io,
    path::{Path, PathBuf},
};

/// An absolute path with its symbolic links resolved.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::cli) struct LocalPath(PathBuf);
impl LocalPath {
    pub fn canonical(path: &Path) -> io::Result<Self> {
        path.canonicalize().map(Self)
    }
    pub fn as_path(&self) -> &Path {
        &self.0
    }
    /// The last component, for `raw:fileName`.
    pub fn name(&self) -> Option<String> {
        let name = self.0.file_name()?;
        Some(name.to_string_lossy().into_owned())
    }
    /// The `file:` IRI, percent-encoded.
    pub fn iri(&self) -> io::Result<NamedNode> {
        let url = url::Url::from_file_path(&self.0)
            .map_err(|()| io::Error::other("the input path cannot be written as a file IRI"))?;
        NamedNode::new(url.as_str()).map_err(io::Error::other)
    }
    /// SHA-256 over the bytes of the path: on Unix its raw bytes, elsewhere UTF-8.
    pub fn digest(&self) -> PathDigest {
        PathDigest(Sha256::digest(self.bytes()).into())
    }
    #[cfg(unix)]
    fn bytes(&self) -> Cow<'_, [u8]> {
        self.0.as_os_str().as_bytes().into()
    }
    #[cfg(not(unix))]
    fn bytes(&self) -> Cow<'_, [u8]> {
        self.0.to_string_lossy().into_owned().into_bytes().into()
    }
}

/// SHA-256 of a canonical path. It is not salted, so whoever guesses a path can
/// check it, and an auditor who knows the path can confirm it without a key.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::cli) struct PathDigest([u8; 32]);
impl fmt::Display for PathDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn the_digest_is_the_sha256_of_the_path() {
        let path = LocalPath(PathBuf::from("/a b/é.ttl"));
        let expected = Sha256::digest("/a b/é.ttl".as_bytes());
        let expected: String = expected.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(path.digest().to_string(), expected);
        assert_eq!(path.iri().unwrap().as_str(), "file:///a%20b/%C3%A9.ttl");
    }
}
