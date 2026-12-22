//! The default fetch remote of a work tree, without credentials.
use super::forge::ForgeRepository;
use crate::cli::metadata::{
    describe::Statements,
    vocab::{prov, raw},
};
use gix::url::Scheme;
use oxrdf::{Literal, NamedNode};
use std::io;

/// A remote without the user, password or HTTP query and fragment of its URL,
/// where tokens hide.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum GitRemote {
    /// A `git`, `ssh`, `http` or `https` remote with a host.
    Network(Box<gix::Url>),
    /// A path on this machine, a `file:` URL or a remote helper.
    Local(Box<gix::Url>),
}
impl GitRemote {
    pub fn new(url: &gix::Url) -> Option<Self> {
        let network = matches!(
            url.scheme,
            Scheme::Git | Scheme::Ssh | Scheme::Http | Scheme::Https
        ) && url.host().is_some_and(|host| !host.is_empty());
        let path = match url.scheme {
            Scheme::Http | Scheme::Https => url.path_query_fragment().path.to_owned(),
            _ => url.path.clone(),
        };
        let clean = gix::Url::from_parts(
            url.scheme.clone(),
            None,
            None,
            url.host().map(str::to_owned),
            url.port,
            path,
            url.serialize_alternative_form,
        )
        .ok()?;
        let clean = Box::new(clean);
        Some(if network {
            Self::Network(clean)
        } else {
            Self::Local(clean)
        })
    }
    pub fn is_usable(&self) -> bool {
        matches!(self, Self::Network(_))
    }
    fn url(&self) -> &gix::Url {
        match self {
            Self::Network(url) | Self::Local(url) => url,
        }
    }
    pub fn forge(&self) -> Option<ForgeRepository> {
        match self {
            Self::Network(url) => ForgeRepository::new(url),
            Self::Local(_) => None,
        }
    }
    fn text(&self) -> String {
        self.url().to_bstring().to_string()
    }
    /// The remote as an IRI: a network URL, not in scp form.
    fn iri(&self) -> Option<NamedNode> {
        if !self.is_usable() || self.url().serialize_alternative_form {
            return None;
        }
        let text = self.text();
        url::Url::parse(&text).ok()?;
        NamedNode::new(text).ok()
    }
    pub fn describe(&self, input: &NamedNode, out: &mut Statements<'_, '_>) -> io::Result<()> {
        let text = self.text();
        out.state(
            input,
            raw::GIT_REPOSITORY,
            Literal::new_simple_literal(&text),
        )?;
        if let Some(iri) = self.iri() {
            out.state(input, prov::WAS_DERIVED_FROM, iri)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn remote(text: &str) -> GitRemote {
        GitRemote::new(&gix::Url::from_bytes(text.into()).unwrap()).unwrap()
    }
    #[test]
    fn credentials_are_removed() {
        let remote = remote("https://user:token@github.com/o/r.git");
        assert_eq!(remote.text(), "https://github.com/o/r.git");
        assert!(remote.is_usable());
        let scp = self::remote("git@github.com:o/r.git");
        assert_eq!(scp.text(), "github.com:o/r.git");
        assert!(scp.forge().is_some());
        assert_eq!(scp.iri(), None);
        let query = self::remote("https://github.com/o/r.git?token=x#y");
        assert_eq!(query.text(), "https://github.com/o/r.git");
    }
    #[test]
    fn local_remotes_are_not_usable() {
        for text in ["/some/path", "file:///some/path", "../relative"] {
            let remote = remote(text);
            assert_eq!(remote.text(), text);
            assert!(!remote.is_usable());
        }
    }
}
