//! The default fetch remote of a work tree, without credentials.
use super::forge::ForgeRepository;
use crate::cli::metadata::{
    describe::Statements,
    vocab::{prov, raw},
};
use gix::url::Scheme;
use oxrdf::{Literal, NamedNode};
use std::io;

/// A remote that names a place others can reach, or one on the local disk.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum GitRemote {
    /// A URL with a host, its user and password removed.
    Url(gix::Url),
    /// A `file:` URL or a plain path, verbatim. It names a local folder.
    LocalPath(String),
}
impl GitRemote {
    pub fn new(url: &gix::Url) -> Self {
        if url.scheme == Scheme::File || url.host().is_none() {
            return Self::LocalPath(url.to_bstring().to_string());
        }
        let mut url = url.clone();
        // Tokens are often in the user part, and ssh user names can be personal.
        url.set_user(None);
        url.set_password(None);
        Self::Url(url)
    }
    pub fn is_usable(&self) -> bool {
        matches!(self, Self::Url(_))
    }
    pub fn forge(&self) -> Option<ForgeRepository> {
        match self {
            Self::Url(url) => ForgeRepository::new(url),
            Self::LocalPath(_) => None,
        }
    }
    fn text(&self) -> String {
        match self {
            Self::Url(url) => url.to_bstring().to_string(),
            Self::LocalPath(path) => path.clone(),
        }
    }
    pub fn describe(&self, input: &NamedNode, out: &mut Statements<'_>) -> io::Result<()> {
        let text = self.text();
        out.state(
            input,
            raw::GIT_REPOSITORY,
            Literal::new_simple_literal(&text),
        )?;
        if let (Self::Url(_), Ok(iri)) = (self, NamedNode::new(text)) {
            out.state(input, prov::WAS_DERIVED_FROM, iri)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn remote(text: &str) -> GitRemote {
        GitRemote::new(&gix::Url::from_bytes(text.into()).unwrap())
    }
    #[test]
    fn credentials_are_removed() {
        let remote = remote("https://user:token@github.com/o/r.git");
        assert_eq!(remote.text(), "https://github.com/o/r.git");
        assert!(remote.is_usable());
        let scp = self::remote("git@github.com:o/r.git");
        assert_eq!(scp.text(), "github.com:o/r.git");
        assert!(scp.forge().is_some());
    }
    #[test]
    fn local_remotes_are_not_usable() {
        for text in ["/some/path", "file:///some/path", "../relative"] {
            let remote = remote(text);
            assert_eq!(remote, GitRemote::LocalPath(text.to_owned()), "{text}");
            assert!(!remote.is_usable());
        }
    }
}
