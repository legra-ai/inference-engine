//! The deepest folder that all file inputs share.
use super::option::BaseIri;
use std::path::{Component, Path};

/// The canonical path segments of the folder that all file inputs share. A
/// Windows drive is a segment of its own, so that files on different drives,
/// which share no folder, still have different paths below the root.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(in crate::cli) struct InputRoot {
    // bounded: the segments of one path.
    segments: Vec<String>,
    /// Whether any file input was seen.
    found: bool,
}
impl InputRoot {
    /// The root of `paths`; stdin (`-`) and paths that do not exist are left out.
    pub fn new<'p>(paths: impl IntoIterator<Item = &'p Path>) -> Self {
        let mut root = Self::default();
        for path in paths.into_iter().filter(|path| *path != Path::new("-")) {
            let Ok(path) = path.canonicalize() else {
                continue;
            };
            let mut folder = Self::segments_of(&path);
            folder.pop();
            if root.found {
                let shared = root
                    .segments
                    .iter()
                    .zip(&folder)
                    .take_while(|(a, b)| a == b)
                    .count();
                root.segments.truncate(shared);
            } else {
                root.segments = folder;
                root.found = true;
            }
        }
        root
    }
    /// The segments of a canonical path, with its drive, if any, first.
    fn segments_of(path: &Path) -> Vec<String> {
        path.components()
            .filter_map(|component| match component {
                Component::Prefix(prefix) => {
                    let text = prefix.as_os_str().to_string_lossy();
                    let text = text.trim_start_matches(r"\\?\").trim_end_matches(':');
                    Some(text.replace(['\\', ':'], "_"))
                }
                Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
                Component::RootDir | Component::CurDir | Component::ParentDir => None,
            })
            .collect()
    }
    /// The base of the file at `path`: its path below the root, below `base`.
    pub fn base_of(&self, path: &Path, base: &BaseIri) -> std::io::Result<String> {
        let segments = Self::segments_of(&path.canonicalize()?);
        let below = segments
            .iter()
            .skip(self.segments.len())
            .map(String::as_str);
        Ok(base.join(below))
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn a_drive_is_a_segment_of_its_own() {
        let path = Path::new(r"\\?\C:\a\r.ttl");
        assert_eq!(InputRoot::segments_of(path), ["C", "a", "r.ttl"]);
        let other = Path::new(r"\\?\D:\a\r.ttl");
        assert_ne!(InputRoot::segments_of(path), InputRoot::segments_of(other));
    }
}
