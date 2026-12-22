//! A canonical path as segments, with its home or top folder.
use crate::cli::metadata::HomeFolder;
use std::path::{Component, Path};

/// The segments of a canonical file path: its Windows drive, if any, and the
/// names below the root.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct PathSegments {
    drive: Option<String>,
    // bounded: the segments of one path.
    names: Vec<String>,
}
impl PathSegments {
    #[cfg(test)]
    pub fn new(drive: Option<String>, names: Vec<String>) -> Self {
        Self { drive, names }
    }
    pub fn of(path: &Path) -> Self {
        let mut drive = None;
        let mut names = Vec::new();
        for component in path.components() {
            match component {
                Component::Prefix(prefix) => {
                    let text = prefix.as_os_str().to_string_lossy();
                    let text = text.trim_start_matches(r"\\?\").trim_end_matches(':');
                    drive = Some(text.replace(['\\', ':'], "_"));
                }
                Component::Normal(name) => names.push(name.to_string_lossy().into_owned()),
                Component::RootDir | Component::CurDir | Component::ParentDir => {}
            }
        }
        Self { drive, names }
    }
    pub fn names(&self) -> &[String] {
        &self.names
    }
    /// The folder that nothing above may show: the home folder the file is in,
    /// else the top folder below the root, else the root.
    pub fn private_top(&self) -> (Option<&str>, &[String]) {
        let folders = &self.names[..self.names.len().saturating_sub(1)];
        let names: Vec<&str> = folders.iter().map(String::as_str).collect();
        let length = HomeFolder::length(&names, self.drive.is_some()).unwrap_or(1);
        (self.drive.as_deref(), &folders[..length.min(folders.len())])
    }
    /// The folder of the file.
    pub fn folder(&self) -> &[String] {
        &self.names[..self.names.len().saturating_sub(1)]
    }
}
