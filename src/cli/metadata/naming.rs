//! `--distribution <PATH>=<IRI>`: the user's own IRI for an input.
use crate::cli::rdf::NamedNode;
use std::{
    fmt,
    path::{Path, PathBuf},
    str::FromStr,
};

/// An input, as named on the command line, and the IRI that it has.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::cli) struct DistributionName {
    path: PathBuf,
    iri: NamedNode,
}
impl DistributionName {
    pub fn iri(&self) -> &NamedNode {
        &self.iri
    }
    /// Whether this names the input at `input`: the same text, or the same file.
    pub fn names(&self, input: &Path) -> bool {
        if self.path == input {
            return true;
        }
        let stdin = Path::new("-");
        if self.path == stdin || input == stdin {
            return false;
        }
        match (self.path.canonicalize(), input.canonicalize()) {
            (Ok(named), Ok(input)) => named == input,
            _ => false,
        }
    }
}
impl FromStr for DistributionName {
    type Err = String;
    /// The text is split at the first `=` that an absolute IRI follows, so a
    /// path may contain `=` and the IRI may have a query.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        for (at, _) in text.match_indices('=') {
            let (path, iri) = (&text[..at], &text[at + 1..]);
            if let Ok(iri) = NamedNode::new(iri) {
                if path.is_empty() {
                    return Err(format!("{text:?} names no input before ="));
                }
                return Ok(Self {
                    path: PathBuf::from(path),
                    iri,
                });
            }
        }
        Err(format!(
            "{text:?} must be <PATH>=<IRI>, with an absolute IRI after the ="
        ))
    }
}
impl fmt::Display for DistributionName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}={}", self.path.display(), self.iri.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_iri_starts_after_the_first_equals_sign_that_an_iri_follows() {
        let name: DistributionName = "a=b.ttl=https://x.example/d?v=1".parse().unwrap();
        assert_eq!(name.path, Path::new("a=b.ttl"));
        assert_eq!(name.iri().as_str(), "https://x.example/d?v=1");
        assert!("data.ttl".parse::<DistributionName>().is_err());
        assert!("data.ttl=not an iri".parse::<DistributionName>().is_err());
        assert!("data.ttl=relative/iri".parse::<DistributionName>().is_err());
        assert!("=https://x.example/".parse::<DistributionName>().is_err());
    }
}
