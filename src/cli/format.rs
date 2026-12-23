//! The RDF formats that the command reads and writes.
use clap::ValueEnum;
use std::path::Path;

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq)]
pub(super) enum Format {
    Nt,
    Nq,
    Ttl,
    Trig,
}
impl Format {
    pub fn from_path(path: &Path) -> anyhow::Result<Self> {
        match path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("nt") => Ok(Self::Nt),
            Some("nq") => Ok(Self::Nq),
            Some("ttl") => Ok(Self::Ttl),
            Some("trig") => Ok(Self::Trig),
            _ => anyhow::bail!(
                "unknown RDF format for {}; use .nt/.nq/.ttl/.trig or an explicit format",
                path.display()
            ),
        }
    }
    pub fn rdf(self) -> oxrdfio::RdfFormat {
        match self {
            Self::Nt => oxrdfio::RdfFormat::NTriples,
            Self::Nq => oxrdfio::RdfFormat::NQuads,
            Self::Ttl => oxrdfio::RdfFormat::Turtle,
            Self::Trig => oxrdfio::RdfFormat::TriG,
        }
    }
}
