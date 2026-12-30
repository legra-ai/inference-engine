//! The file that keeps an output until it is complete.
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
};
use tempfile::{Builder, NamedTempFile};

/// Nobody else can read it.
pub(super) enum Unfinished {
    /// It has no name, so the system removes it when the process ends, however that ends. It can
    /// get a name in its folder.
    Unnamed {
        file: File,
        place: Place,
        /// Whether it was made from the old file, and so has the access control list and the
        /// attributes of that.
        is_successor: bool,
    },
    /// The same, where the system cannot give a name later. It stays if the process is stopped.
    Named(NamedTempFile),
    /// It has no name and needs none, since it is only copied.
    Apart(File),
}
impl Unfinished {
    pub fn apart(scratch: &Path) -> io::Result<Self> {
        tempfile::tempfile_in(scratch).map(Self::Apart)
    }
    /// In the same folder as the output, and with a name that tells what it is for.
    pub fn beside(output: &Path) -> io::Result<Self> {
        let place = Place::beside(output);
        // Only a try shows what the system and the disk can do. A name can be given once.
        if let Ok(tried) = tempfile::tempfile_in(&place.folder)
            && place.name(&tried, Place::COMPLETE).is_ok()
        {
            let file = tempfile::tempfile_in(&place.folder)?;
            return Ok(Self::Unnamed {
                file,
                place,
                is_successor: false,
            });
        }
        place
            .names(Place::COMPLETE)
            .tempfile_in(&place.folder)
            .map(Self::Named)
    }
    /// The same for a file that exists, with all that it has beside its content. `None` if the
    /// system cannot make one or would not let it replace the file.
    #[cfg(target_os = "macos")]
    pub fn successor(output: &Path) -> io::Result<Option<Self>> {
        use rustix::fs::{Access, access};
        /// `_DELETE_OK` of `sys/unistd.h`.
        const DELETE: Access = Access::from_bits_retain(1 << 12);
        // An access control list can deny this, and the clone would have the same list.
        if access(output, DELETE).is_err() {
            return Ok(None);
        }
        let place = Place::beside(output);
        let old = File::open(output);
        let Ok(clone) = old.and_then(|old| place.name(&old, Place::OLD)) else {
            return Ok(None);
        };
        let (file, path) = clone.into_parts();
        let name = path.to_path_buf();
        path.close().map_err(|error| {
            let text = format!(
                "{error}; {} is a copy of it and can be deleted",
                name.display()
            );
            io::Error::new(error.kind(), text)
        })?;
        let emptied = file.set_len(0).is_ok();
        Ok(emptied.then_some(Self::Unnamed {
            file,
            place,
            is_successor: true,
        }))
    }
    /// Only macOS can make one.
    #[cfg(not(target_os = "macos"))]
    pub const fn successor(_: &Path) -> io::Result<Option<Self>> {
        Ok(None)
    }
    pub const fn is_successor(&self) -> bool {
        matches!(
            self,
            Self::Unnamed {
                is_successor: true,
                ..
            }
        )
    }
    pub fn file_mut(&mut self) -> &mut File {
        match self {
            Self::Unnamed { file, .. } | Self::Apart(file) => file,
            Self::Named(file) => file.as_file_mut(),
        }
    }
    pub fn into_file(self) -> File {
        match self {
            Self::Unnamed { file, .. } | Self::Apart(file) => file,
            Self::Named(file) => file.into_file(),
        }
    }
    /// Make sure that all of it is on the disk, or the renamed file could be empty after a crash.
    pub fn complete(&self) -> io::Result<()> {
        match self {
            Self::Unnamed { file, .. } => file.sync_all(),
            Self::Named(file) => file.as_file().sync_all(),
            Self::Apart(_) => Ok(()),
        }
    }
    /// The same file with a name, or as it is if it can have none.
    pub fn named(self) -> Result<NamedTempFile, File> {
        match self {
            Self::Unnamed { file, place, .. } => {
                place.name(&file, Place::COMPLETE).map_err(|_| file)
            }
            Self::Named(file) => Ok(file),
            Self::Apart(file) => Err(file),
        }
    }
}

/// The folder of an output, and how files for it are called there.
pub(super) struct Place {
    folder: PathBuf,
    start: String,
}
impl Place {
    /// A longer name could get too long with what is added.
    const LENGTH: usize = 200;
    /// How the name of a result ends.
    const COMPLETE: &str = ".partial";
    /// How the name of a copy of the old file ends, which has it for a moment.
    #[cfg(target_os = "macos")]
    const OLD: &str = ".old";

    fn beside(output: &Path) -> Self {
        let name = output.file_name().map(|name| name.to_string_lossy());
        let name = name.filter(|name| name.len() <= Self::LENGTH);
        Self {
            folder: output.parent().unwrap_or(Path::new(".")).to_owned(),
            start: format!(".{}.", name.as_deref().unwrap_or("output")),
        }
    }
    fn names<'a>(&'a self, end: &'a str) -> Builder<'a, 'a> {
        let mut names = Builder::new();
        names.prefix(&self.start).suffix(end);
        names
    }
    fn name(&self, file: &File, end: &str) -> io::Result<NamedTempFile> {
        self.names(end)
            .make_in(&self.folder, |path| Self::link(file, path))
    }
    #[cfg(target_os = "linux")]
    fn link(file: &File, path: &Path) -> io::Result<File> {
        use rustix::fs::{AtFlags, CWD, linkat};
        use std::os::fd::AsRawFd;
        let unnamed = format!("/proc/self/fd/{}", file.as_raw_fd());
        linkat(CWD, unnamed, CWD, path, AtFlags::SYMLINK_FOLLOW)?;
        file.try_clone()
    }
    /// Another file with the same blocks, so this takes no time and no space. It gets the access
    /// control list too.
    #[cfg(target_os = "macos")]
    fn link(file: &File, path: &Path) -> io::Result<File> {
        use rustix::fs::{CWD, CloneFlags, fclonefileat};
        /// `CLONE_ACL` of `sys/clonefile.h`.
        const WITH_ACCESS_LIST: CloneFlags = CloneFlags::from_bits_retain(4);
        fclonefileat(file, CWD, path, WITH_ACCESS_LIST)?;
        let file = File::options().read(true).write(true).open(path);
        // Nobody else knows this file yet.
        file.inspect_err(|_| drop(std::fs::remove_file(path)))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn link(_: &File, _: &Path) -> io::Result<File> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
