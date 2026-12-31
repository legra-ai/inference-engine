//! The file that a complete output replaces.
use super::{buffered, unfinished::Unfinished};
#[cfg(unix)]
use std::fs;
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub(super) struct Replaced {
    path: PathBuf,
    /// Whether there was a file before the run.
    exists: bool,
}
impl Replaced {
    pub const fn absent(path: PathBuf) -> Self {
        let exists = false;
        Self { path, exists }
    }
    pub const fn existing(path: PathBuf) -> Self {
        let exists = true;
        Self { path, exists }
    }
    pub fn unfinished(&self, scratch: &Path) -> io::Result<Unfinished> {
        if self.exists {
            let successor = Unfinished::successor(&self.path);
            if let Some(successor) = successor.map_err(|error| self.unchanged(&error))? {
                return Ok(successor);
            }
        }
        match Unfinished::beside(&self.path) {
            // The folder takes no new files, but this one can be written.
            Err(_) if self.exists => {
                let name = self.path.file_name().unwrap_or_default();
                Unfinished::beside(&scratch.join(name)).map_err(|error| self.unchanged(&error))
            }
            made => made.map_err(|error| self.unchanged(&error)),
        }
    }
    /// What went wrong before anything happened to the file.
    pub fn unchanged(&self, error: &io::Error) -> io::Error {
        let state = match self.exists {
            true => "its old content is unchanged",
            false => "it was not made",
        };
        let path = self.path.display();
        let text = format!("cannot write the output {path}: {error}; {state}");
        io::Error::new(error.kind(), text)
    }
    /// Replace the file in one step, or write into it if it would lose something or if the system
    /// refuses that.
    pub fn publish(self, unfinished: Unfinished) -> io::Result<()> {
        let has_all = unfinished.is_successor();
        match unfinished.named() {
            Ok(file) => match self.replace(file, has_all) {
                Ok(()) => Ok(()),
                Err(complete) => self.write(complete.as_file().try_clone()?, Some(complete)),
            },
            Err(complete) => self.write(complete, None),
        }
    }
    /// Gives the complete output back if it cannot replace the file. `has_all` says that it has the
    /// access control list and the attributes of the file.
    fn replace(&self, file: NamedTempFile, has_all: bool) -> Result<(), NamedTempFile> {
        if !self.hand_over(file.as_file(), has_all).unwrap_or(false) {
            return Err(file);
        }
        let replaced = file.persist(&self.path);
        replaced.map(drop).map_err(|error| error.file)
    }
    /// The complete output keeps its name until all of it is written, as it is the only good one
    /// from the moment that the file is empty.
    fn write(&self, complete: File, named: Option<NamedTempFile>) -> io::Result<()> {
        let mut options = File::options();
        // If this is refused, nothing has changed.
        options.write(true).create(true).truncate(false);
        let file = options.open(&self.path);
        let emptied = file.and_then(|file| file.set_len(0).map(|()| file));
        let mut file = emptied.map_err(|error| self.unchanged(&error))?;
        let written = buffered::copy(complete, &mut file).and_then(|()| file.sync_all());
        written.map_err(|error| self.incomplete(&error, named))
    }
    fn incomplete(&self, error: &io::Error, named: Option<NamedTempFile>) -> io::Error {
        let kept = named.and_then(|file| file.keep().ok());
        let rest = match (kept, self.exists) {
            (Some((_, path)), _) => format!("; the complete result is in {}", path.display()),
            (None, true) => "; its old content and the complete result are gone".to_owned(),
            (None, false) => "; the complete result is gone".to_owned(),
        };
        let path = self.path.display();
        let text = format!("the output {path} is incomplete: {error}{rest}");
        io::Error::new(error.kind(), text)
    }
    /// Give the complete output all that the file has beside its content, or the mode of any new
    /// file. Whether that was possible.
    #[cfg(unix)]
    fn hand_over(&self, file: &File, has_all: bool) -> io::Result<bool> {
        use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown};
        let old = match fs::metadata(&self.path) {
            Ok(old) => old,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                file.set_permissions(self.usual()?)?;
                return Ok(true);
            }
            Err(error) => return Err(error),
        };
        // The other names of the file would keep the old content.
        if old.nlink() > 1 {
            return Ok(false);
        }
        let new = file.metadata()?;
        let owner = (old.uid() != new.uid()).then_some(old.uid());
        let group = (old.gid() != new.gid()).then_some(old.gid());
        if owner.is_some() || group.is_some() {
            // Often only the administrator may do this.
            fchown(file, owner, group)?;
        }
        file.set_permissions(fs::Permissions::from_mode(old.mode() & 0o777))?;
        // After the mode, which is a part of an access control list.
        #[cfg(target_os = "linux")]
        let has_all = has_all || super::attributes::Attributes::are_kept(&self.path, file)?;
        Ok(has_all)
    }
    /// Nothing here can read an access control list, and without that of the old file others could
    /// get more rights.
    #[cfg(not(unix))]
    fn hand_over(&self, _: &File, has_all: bool) -> io::Result<bool> {
        Ok(has_all || !self.path.try_exists()?)
    }
    /// The mode of a new file. Only the system knows what it takes away from it.
    #[cfg(unix)]
    fn usual(&self) -> io::Result<fs::Permissions> {
        use std::os::unix::fs::PermissionsExt;
        let folder = self.path.parent().unwrap_or(Path::new("."));
        let new = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o666))
            .tempfile_in(folder)?;
        Ok(new.as_file().metadata()?.permissions())
    }
}
