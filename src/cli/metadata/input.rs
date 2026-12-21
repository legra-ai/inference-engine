//! What is known about one input after it was read to its end.
use super::{
    describe::Statements,
    name::{ContentDigest, Namespace},
    timestamp::Timestamp,
    vocab::{dcat, dcterms, prov, raw, spdx},
};
use crate::cli::args::Format;
use oxrdf::{
    Literal, NamedNode,
    vocab::{rdf, xsd},
};
use sha2::{Digest, Sha256};
use std::{io, path::Path};

/// Counts and hashes the bytes of one input while they are read.
#[derive(Default)]
pub(in crate::cli) struct Fingerprint {
    hash: Sha256,
    bytes: u64,
}
impl Fingerprint {
    pub fn update(&mut self, bytes: &[u8]) {
        self.hash.update(bytes);
        self.bytes += bytes.len() as u64;
    }
}

/// A regular file, as opposed to a pipe or a device.
struct Location {
    name: String,
    url: Option<NamedNode>,
    modified: Option<Timestamp>,
}
/// One input document.
pub(in crate::cli) struct Input {
    digest: ContentDigest,
    bytes: u64,
    format: Format,
    location: Option<Location>,
}
impl Input {
    /// Describe what was read from `path`, or from stdin.
    pub fn new(path: Option<&Path>, format: Format, read: Fingerprint) -> io::Result<Self> {
        Ok(Self {
            digest: ContentDigest(read.hash.finalize().into()),
            bytes: read.bytes,
            format,
            location: path.map(Location::of).transpose()?.flatten(),
        })
    }
    pub fn digest(&self) -> ContentDigest {
        self.digest
    }
    pub fn iri(&self) -> NamedNode {
        Namespace::shared().iri(&format!("source/{}", self.digest))
    }
    /// State what this input is and where it came from.
    pub fn describe(&self, out: &mut Statements<'_>) -> io::Result<()> {
        let input = self.iri();
        for class in [raw::SOURCE, prov::ENTITY, dcat::DISTRIBUTION] {
            out.state(&input, rdf::TYPE, class)?;
        }
        let media_type = format!(
            "https://www.iana.org/assignments/media-types/{}",
            self.format.media_type()
        );
        out.state(
            &input,
            dcat::MEDIA_TYPE,
            NamedNode::new_unchecked(media_type),
        )?;
        let size = Literal::new_typed_literal(self.bytes.to_string(), xsd::NON_NEGATIVE_INTEGER);
        out.state(&input, dcat::BYTE_SIZE, size)?;
        if let Some(location) = &self.location {
            location.describe(&input, out)?;
        }
        let checksum = Namespace::shared().iri(&format!("source/{}/checksum", self.digest));
        out.state(&input, spdx::CHECKSUM, checksum.clone())?;
        out.state(&checksum, rdf::TYPE, spdx::CHECKSUM_CLASS)?;
        out.state(&checksum, spdx::ALGORITHM, spdx::SHA256)?;
        let value = Literal::new_typed_literal(self.digest.to_string(), xsd::HEX_BINARY);
        out.state(&checksum, spdx::CHECKSUM_VALUE, value)
    }
}
impl Location {
    fn of(path: &Path) -> io::Result<Option<Self>> {
        let metadata = std::fs::metadata(path)?;
        if !metadata.is_file() {
            return Ok(None);
        }
        let path = path.canonicalize()?;
        let Some(name) = path.file_name() else {
            return Ok(None);
        };
        let url = url::Url::from_file_path(&path).ok();
        Ok(Some(Self {
            name: name.to_string_lossy().into_owned(),
            url: url
                .map(|url| NamedNode::new(url.as_str()).map_err(io::Error::other))
                .transpose()?,
            modified: metadata.modified().ok().map(Timestamp::from),
        }))
    }
    fn describe(&self, input: &NamedNode, out: &mut Statements<'_>) -> io::Result<()> {
        out.state(input, rdf::TYPE, raw::FILE)?;
        let name = Literal::new_simple_literal(self.name.as_str());
        out.state(input, raw::FILE_NAME, name.clone())?;
        out.state(input, dcterms::TITLE, name)?;
        if let Some(url) = &self.url {
            out.state(input, dcat::DOWNLOAD_URL, url.clone())?;
            out.state(input, prov::AT_LOCATION, url.clone())?;
        }
        if let Some(modified) = self.modified {
            out.state(input, dcterms::MODIFIED, modified.literal())?;
        }
        Ok(())
    }
}
