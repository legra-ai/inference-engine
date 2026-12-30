//! The file that keeps an output until it is complete.
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
};
use tempfile::{Builder, NamedTempFile};

/// Only its owner can read it.
pub(super) enum Unfinished {
    /// It has no name, so the system removes it when the process ends, however that ends. It can
    /// get a name in its folder.
    Unnamed(File, Place),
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
            && place.name(&tried).is_ok()
        {
            let file = tempfile::tempfile_in(&place.folder)?;
            return Ok(Self::Unnamed(file, place));
        }
        place.names().tempfile_in(&place.folder).map(Self::Named)
    }
    pub fn file_mut(&mut self) -> &mut File {
        match self {
            Self::Unnamed(file, _) | Self::Apart(file) => file,
            Self::Named(file) => file.as_file_mut(),
        }
    }
    pub fn into_file(self) -> File {
        match self {
            Self::Unnamed(file, _) | Self::Apart(file) => file,
            Self::Named(file) => file.into_file(),
        }
    }
    /// Make sure that all of it is on the disk, or the renamed file could be empty after a crash.
    pub fn complete(&self) -> io::Result<()> {
        match self {
            Self::Unnamed(file, _) => file.sync_all(),
            Self::Named(file) => file.as_file().sync_all(),
            Self::Apart(_) => Ok(()),
        }
    }
    /// The same file with a name, or as it is if it can have none.
    pub fn named(self) -> Result<NamedTempFile, File> {
        match self {
            Self::Unnamed(file, place) => place.name(&file).map_err(|_| file),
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

    fn beside(output: &Path) -> Self {
        let name = output.file_name().map(|name| name.to_string_lossy());
        let name = name.filter(|name| name.len() <= Self::LENGTH);
        Self {
            folder: output.parent().unwrap_or(Path::new(".")).to_owned(),
            start: format!(".{}.", name.as_deref().unwrap_or("output")),
        }
    }
    fn names(&self) -> Builder<'_, 'static> {
        let mut names = Builder::new();
        names.prefix(&self.start).suffix(".partial");
        names
    }
    fn name(&self, file: &File) -> io::Result<NamedTempFile> {
        self.names()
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
    /// Another file with the same blocks, so this takes no time and no space.
    #[cfg(target_os = "macos")]
    fn link(file: &File, path: &Path) -> io::Result<File> {
        use rustix::fs::{CWD, CloneFlags, fclonefileat};
        fclonefileat(file, CWD, path, CloneFlags::empty())?;
        File::options().read(true).write(true).open(path)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn link(_: &File, _: &Path) -> io::Result<File> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
