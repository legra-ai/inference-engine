//! Inputs grouped by the private folder they are in.
use super::segments::PathSegments;
use crate::cli::{
    base::option::BaseIri,
    metadata::{HomeFolder, PersonalData},
};
use std::{io, path::Path};

/// The files below one home folder, or one top folder: their deepest shared
/// folder, and the private folder that it is at or below.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Group {
    drive: Option<String>,
    top: Vec<String>,
    // bounded: the segments of one path.
    shared: Vec<String>,
}
impl Group {
    fn holds(&self, file: &PathSegments) -> bool {
        let (drive, top) = file.private_top();
        self.drive.as_deref() == drive && self.top == top
    }
    fn add(&mut self, file: &PathSegments) {
        let common = self
            .shared
            .iter()
            .zip(file.folder())
            .take_while(|(a, b)| a == b)
            .count();
        self.shared.truncate(common);
    }
}

/// Where the paths of the input files are shown from. Files in one home folder,
/// or below one top folder, share a group; its deepest shared folder is the
/// root of their paths, so nothing above it shows. With more than one group,
/// every group gets a number, `1` and up in the order the inputs first name it,
/// as the first segment of its paths; so do the paths of one group when one of
/// them starts like a home folder.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(in crate::cli) struct InputRoot {
    // bounded: at most one group per input, of which there are at most 1024.
    groups: Vec<Group>,
    /// Whether paths start with a group number.
    numbered: bool,
}
impl InputRoot {
    /// The root of `paths`; stdin (`-`) and paths that do not exist are left out.
    pub fn new<'p>(paths: impl IntoIterator<Item = &'p Path>) -> Self {
        let files = paths
            .into_iter()
            .filter(|path| *path != Path::new("-"))
            .filter_map(|path| path.canonicalize().ok())
            .map(|path| PathSegments::of(&path));
        Self::of_segments(files)
    }
    pub(super) fn of_segments(files: impl IntoIterator<Item = PathSegments>) -> Self {
        let mut root = Self::default();
        // bounded: at most 1024 inputs.
        let files: Vec<PathSegments> = files.into_iter().collect();
        for file in &files {
            match root.groups.iter_mut().find(|group| group.holds(file)) {
                Some(group) => group.add(file),
                None => {
                    let (drive, top) = file.private_top();
                    root.groups.push(Group {
                        drive: drive.map(str::to_owned),
                        top: top.to_vec(),
                        shared: file.folder().to_vec(),
                    });
                }
            }
        }
        // A shown path that starts like a home folder, `Users/<x>` or `root`,
        // would read as one; a number in front of it says that it is not.
        root.numbered = root.groups.len() > 1
            || files
                .iter()
                .any(|file| root.shown(file).is_some_and(Self::looks_like_home));
        root
    }
    /// The segments of `file` below its group.
    fn shown<'f>(&self, file: &'f PathSegments) -> Option<&'f [String]> {
        let group = self.groups.iter().find(|group| group.holds(file))?;
        Some(&file.names()[group.shared.len()..])
    }
    fn looks_like_home(shown: &[String]) -> bool {
        let names: Vec<&str> = shown.iter().map(String::as_str).collect();
        HomeFolder::length(&names, false).is_some() || HomeFolder::length(&names, true).is_some()
    }
    /// The base of the file at `path`: its path below its group, below `base`.
    pub fn base_of(&self, path: &Path, base: &BaseIri) -> io::Result<String> {
        self.base_of_segments(&PathSegments::of(&path.canonicalize()?), base)
    }
    pub(super) fn base_of_segments(
        &self,
        file: &PathSegments,
        base: &BaseIri,
    ) -> io::Result<String> {
        let found = self
            .groups
            .iter()
            .enumerate()
            .find(|(_, group)| group.holds(file));
        let Some((index, group)) = found else {
            return Err(io::Error::other(
                "internal error: an input file has no group",
            ));
        };
        let number = self.numbered.then(|| (index + 1).to_string());
        let below = file.names()[group.shared.len()..]
            .iter()
            .map(String::as_str);
        let iri = base.join(number.as_deref().into_iter().chain(below));
        // By construction no home folder shows; this guards that construction.
        if PersonalData::names_an_account(&iri) && !PersonalData::names_an_account(base.as_str()) {
            return Err(io::Error::other(format!(
                "internal error: the base of an input would name a home folder: {}",
                file.names().last().map_or("", String::as_str)
            )));
        }
        Ok(iri)
    }
}
