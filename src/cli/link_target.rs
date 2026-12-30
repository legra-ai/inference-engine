//! Where a path of an output leads.
use std::{
    fs, io,
    path::{Component, Path, PathBuf, Prefix},
};

/// What a path stands for when its links are followed. The target may be absent.
pub(super) enum LinkTarget {
    Stdout,
    /// An open file of this process or another one, or a device of Windows.
    Descriptor(PathBuf),
    Path(PathBuf),
}
impl LinkTarget {
    /// As many as Linux follows.
    const LINKS: usize = 40;

    pub fn of(path: &Path) -> io::Result<Self> {
        let mut path = std::path::absolute(path)?;
        for _ in 0..=Self::LINKS {
            if ["/dev/stdout", "/dev/fd/1", "/proc/self/fd/1"]
                .iter()
                .any(|stdout| path == Path::new(stdout))
            {
                return Ok(Self::Stdout);
            }
            let folder = path.parent().unwrap_or(Path::new(""));
            if folder == Path::new("/dev/fd")
                || Self::is_device(&path)
                || (folder.starts_with("/proc") && folder.ends_with("fd"))
            {
                return Ok(Self::Descriptor(path));
            }
            match fs::read_link(&path) {
                Ok(target) => path = folder.join(target),
                // Not a link, or nothing.
                Err(_) => return Ok(Self::Path(path)),
            }
        }
        Err(io::Error::other("too many symbolic links"))
    }
    /// Such as `NUL`, of which Windows does not always say that it is no file.
    fn is_device(path: &Path) -> bool {
        match path.components().next() {
            Some(Component::Prefix(prefix)) => matches!(prefix.kind(), Prefix::DeviceNS(_)),
            _ => false,
        }
    }
}
