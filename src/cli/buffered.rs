//! An output that appears only when it is complete.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf, Prefix},
};
use tempfile::NamedTempFile;

/// The unfinished output, and where it goes.
pub(super) struct Buffered {
    // Only its owner can read it until it is complete.
    file: NamedTempFile,
    goal: Goal,
}
impl Buffered {
    /// Fails if the complete output could not be written, as far as that is known already.
    pub fn create(path: Option<&Path>, scratch: &Path) -> io::Result<Self> {
        let goal = path.map_or(Ok(Goal::Stdout), Goal::at)?;
        let file = match &goal {
            Goal::File(replaced) => replaced.unfinished()?,
            Goal::Stdout | Goal::Stream(_) => NamedTempFile::new_in(scratch)?,
        };
        Ok(Self { file, goal })
    }
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all(bytes)
    }
    pub fn publish(self) -> io::Result<()> {
        let mut file = self.file;
        match self.goal {
            Goal::File(replaced) => replaced.replace(file),
            Goal::Stdout => Self::copy(file.as_file_mut(), &mut io::stdout().lock()),
            Goal::Stream(mut stream) => {
                // It can be a descriptor of a file.
                if stream.metadata().is_ok_and(|stream| stream.is_file()) {
                    stream.set_len(0)?;
                }
                Self::copy(file.as_file_mut(), &mut stream)
            }
        }
    }
    fn copy(file: &mut File, goal: &mut impl Write) -> io::Result<()> {
        file.seek(SeekFrom::Start(0))?;
        io::copy(file, goal)?;
        goal.flush()
    }
}

enum Goal {
    Stdout,
    /// A pipe or a device. It is open from the start, so that a reader sees the end of a failed run.
    Stream(File),
    File(Replaced),
}
impl Goal {
    fn at(path: &Path) -> io::Result<Self> {
        let named = |error: io::Error| {
            let text = format!("cannot write the output {}: {error}", path.display());
            io::Error::new(error.kind(), text)
        };
        let goal = match LinkTarget::of(path).map_err(named)? {
            LinkTarget::Stdout => return Ok(Self::Stdout),
            LinkTarget::Descriptor(path) => {
                Self::Stream(Replaced::for_writing().open(path).map_err(named)?)
            }
            LinkTarget::Path(path) => match fs::metadata(&path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    Self::File(Replaced { path })
                }
                Ok(found) if found.is_file() => {
                    Replaced::for_replacing().open(&path).map_err(named)?;
                    Self::File(Replaced { path })
                }
                // Windows says nothing about some devices.
                _ => Self::Stream(Replaced::for_writing().open(path).map_err(named)?),
            },
        };
        Ok(goal)
    }
}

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

/// A file that the output replaces in one step, or that is new.
struct Replaced {
    path: PathBuf,
}
impl Replaced {
    fn folder(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new("."))
    }
    fn for_writing() -> OpenOptions {
        let mut options = OpenOptions::new();
        options.write(true);
        options
    }
    /// Opens a file only if it can be replaced later.
    fn for_replacing() -> OpenOptions {
        #[cfg_attr(not(windows), expect(unused_mut, reason = "only Windows has more"))]
        let mut options = Self::for_writing();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const GENERIC_WRITE: u32 = 0x4000_0000;
            const DELETE: u32 = 0x0001_0000;
            // Fails if another program keeps the file from being replaced.
            options.access_mode(GENERIC_WRITE | DELETE);
        }
        options
    }
    /// A temporary file beside this one, since only a file of the same disk can replace it.
    fn unfinished(&self) -> io::Result<NamedTempFile> {
        NamedTempFile::new_in(self.folder()).map_err(|error| {
            let text = format!(
                "cannot create a file in {}: {error}. --buffer-output keeps the unfinished output there; make the folder writable, or leave --buffer-output out",
                self.folder().display()
            );
            io::Error::new(error.kind(), text)
        })
    }
    fn replace(self, file: NamedTempFile) -> io::Result<()> {
        #[cfg(unix)]
        self.share(file.as_file())?;
        file.as_file().sync_all()?;
        file.persist(&self.path).map_err(|error| {
            let text = format!("cannot replace {}: {}", self.path.display(), error.error);
            io::Error::new(error.error.kind(), text)
        })?;
        Ok(())
    }
    /// Give the complete output the group, owner and mode of the file that it replaces, or the
    /// mode of any new file.
    #[cfg(unix)]
    fn share(&self, file: &File) -> io::Result<()> {
        use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown};
        let mode = match fs::metadata(&self.path) {
            Ok(old) => {
                let new = file.metadata()?;
                // Often only the administrator may do this.
                let keeps_group =
                    old.gid() == new.gid() || fchown(file, None, Some(old.gid())).is_ok();
                if old.uid() != new.uid() {
                    let _ = fchown(file, Some(old.uid()), None);
                }
                Mode(old.mode()).shared(keeps_group)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                // Only the system knows what it takes away from the mode of a new file.
                let new = tempfile::Builder::new()
                    .permissions(fs::Permissions::from_mode(0o666))
                    .tempfile_in(self.folder())?;
                Mode(new.as_file().metadata()?.mode()).shared(true)
            }
            Err(error) => return Err(error),
        };
        file.set_permissions(fs::Permissions::from_mode(mode.0))
    }
}

/// Who may do what with a file.
#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mode(u32);
#[cfg(unix)]
impl Mode {
    const ALL: u32 = 0o777;
    const GROUP: u32 = 0o070;
    const OTHERS: u32 = 0o007;

    /// The mode of a file that replaces one with this mode. The members of another group could do
    /// before what all others can, so they get no more than that.
    const fn shared(self, keeps_group: bool) -> Self {
        let mode = self.0 & Self::ALL;
        if keeps_group {
            return Self(mode);
        }
        let others = (mode & Self::OTHERS) << 3;
        Self(mode & (!Self::GROUP | others))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::Mode;

    #[test]
    fn another_group_gets_no_more_than_others_have() {
        for (old, expected) in [
            (0o640, 0o600),
            (0o660, 0o600),
            (0o664, 0o644),
            (0o644, 0o644),
            (0o604, 0o604),
            (0o666, 0o666),
            (0o600, 0o600),
            (0o100_640, 0o600),
        ] {
            assert_eq!(Mode(old).shared(false), Mode(expected), "{old:o}");
            assert_eq!(Mode(old).shared(true), Mode(old & 0o777));
        }
    }
}
