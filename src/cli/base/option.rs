//! The value of `--base`.
use std::{fmt, str::FromStr};

/// An absolute IRI without a fragment that ends with `/`: the folder that the
/// paths of the input files are relative to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::cli) struct BaseIri(url::Url);
impl BaseIri {
    /// `file:///`: the root of the paths, without any folder above it.
    pub fn file_root() -> Self {
        Self(url::Url::parse("file:///").expect("file:/// is an IRI"))
    }
    /// The IRI of a file at these path segments below this folder.
    pub fn join<'s>(&self, segments: impl IntoIterator<Item = &'s str>) -> String {
        let mut url = self.0.clone();
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop_if_empty().extend(segments);
        }
        url.into()
    }
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}
impl FromStr for BaseIri {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let url = url::Url::parse(text)
            .map_err(|error| format!("{text:?} is no absolute IRI: {error}"))?;
        if url.cannot_be_a_base() || url.fragment().is_some() || url.query().is_some() {
            return Err(format!(
                "{text:?} must be a hierarchical IRI without query or fragment"
            ));
        }
        if !url.path().ends_with('/') {
            return Err(format!("{text:?} must end with / since it names a folder"));
        }
        Ok(Self(url))
    }
}
impl fmt::Display for BaseIri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.as_str())
    }
}
