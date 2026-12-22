//! Download URLs of a file at a commit, on the forges whose URL scheme is known.
use oxrdf::NamedNode;
use std::io;

/// A forge whose raw-file URLs are known.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Forge {
    GitHub,
    GitLab,
    Codeberg,
    Bitbucket,
}
impl Forge {
    fn of_host(host: &str) -> Option<Self> {
        match host {
            "github.com" => Some(Self::GitHub),
            "gitlab.com" => Some(Self::GitLab),
            "codeberg.org" => Some(Self::Codeberg),
            "bitbucket.org" => Some(Self::Bitbucket),
            _ => None,
        }
    }
    /// Whether a repository path of `count` segments names a repository.
    fn accepts(self, count: usize) -> bool {
        match self {
            Self::GitLab => count >= 2,
            _ => count == 2,
        }
    }
}

/// A repository on a known forge: its host and the segments of its path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ForgeRepository {
    forge: Forge,
    // bounded: the segments of one repository path.
    segments: Vec<String>,
}
impl ForgeRepository {
    pub fn new(url: &gix::Url) -> Option<Self> {
        let forge = Forge::of_host(url.host()?)?;
        let path = std::str::from_utf8(&url.path).ok()?;
        let path = path.trim_matches('/');
        let path = path
            .strip_suffix(".git")
            .unwrap_or(path)
            .trim_end_matches('/');
        let segments: Vec<String> = path.split('/').map(str::to_owned).collect();
        let named = segments.iter().all(|segment| !segment.is_empty());
        (named && forge.accepts(segments.len())).then_some(Self { forge, segments })
    }
    /// The URL that serves the file at `path` as it is in `commit`.
    pub fn download_url(&self, commit: &str, path: &str) -> io::Result<ForgeUrl> {
        let (host, after): (_, &[&str]) = match self.forge {
            Forge::GitHub => ("raw.githubusercontent.com", &[]),
            Forge::GitLab => ("gitlab.com", &["-", "raw"]),
            Forge::Codeberg => ("codeberg.org", &["raw", "commit"]),
            Forge::Bitbucket => ("bitbucket.org", &["raw"]),
        };
        let mut url = url::Url::parse(&format!("https://{host}/")).map_err(io::Error::other)?;
        url.path_segments_mut()
            .map_err(|()| io::Error::other("a forge URL has no path"))?
            .clear()
            .extend(&self.segments)
            .extend(after)
            .push(commit)
            .extend(path.split('/'));
        Ok(ForgeUrl(url))
    }
}

/// A URL that serves the bytes of one file at one commit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::cli::metadata) struct ForgeUrl(url::Url);
impl ForgeUrl {
    #[cfg(test)]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
    pub fn iri(&self) -> io::Result<NamedNode> {
        NamedNode::new(self.0.as_str()).map_err(io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
    fn url(remote: &str, path: &str) -> Option<String> {
        let remote = gix::Url::from_bytes(remote.into()).unwrap();
        let repository = ForgeRepository::new(&remote)?;
        Some(
            repository
                .download_url(COMMIT, path)
                .unwrap()
                .as_str()
                .to_owned(),
        )
    }
    #[test]
    fn each_forge_has_its_raw_url() {
        let cases = [
            (
                "https://github.com/o/r.git",
                format!("https://raw.githubusercontent.com/o/r/{COMMIT}/d/a%20b.ttl"),
            ),
            (
                "git@gitlab.com:group/sub/r.git/",
                format!("https://gitlab.com/group/sub/r/-/raw/{COMMIT}/d/a%20b.ttl"),
            ),
            (
                "ssh://git@codeberg.org/o/r",
                format!("https://codeberg.org/o/r/raw/commit/{COMMIT}/d/a%20b.ttl"),
            ),
            (
                "https://bitbucket.org/o/r.git",
                format!("https://bitbucket.org/o/r/raw/{COMMIT}/d/a%20b.ttl"),
            ),
        ];
        for (remote, expected) in cases {
            assert_eq!(url(remote, "d/a b.ttl"), Some(expected), "{remote}");
        }
        let encoded = url("https://github.com/o/r", "é.ttl").unwrap();
        assert!(encoded.ends_with("/%C3%A9.ttl"), "{encoded}");
    }
    #[test]
    fn other_hosts_and_shapes_have_none() {
        for remote in [
            "https://example.org/o/r.git",
            "https://github.com/o",
            "https://github.com/o/r/x",
            "https://www.github.com/o/r",
        ] {
            assert_eq!(url(remote, "a.ttl"), None, "{remote}");
        }
    }
}
