//! An output that appears only when it is complete.
use super::{link_target::LinkTarget, replaced::Replaced, unfinished::Unfinished};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufReader, Seek, SeekFrom, Write},
    path::Path,
};

/// The unfinished output, and where it goes.
pub(super) struct Buffered {
    unfinished: Unfinished,
    goal: Goal,
}
impl Buffered {
    /// Fails if the complete output could not be written, as far as that is known already.
    pub fn create(goal: Goal, scratch: &Path) -> io::Result<Self> {
        let unfinished = match &goal {
            Goal::File(replaced) => replaced.unfinished(scratch)?,
            Goal::Stdout | Goal::Stream(_) => Unfinished::apart(scratch)?,
        };
        Ok(Self { unfinished, goal })
    }
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let written = self.unfinished.file_mut().write_all(bytes);
        written.map_err(|error| self.goal.unchanged(error))
    }
    /// After this, only what the last step needs can go wrong.
    pub fn complete(&self) -> io::Result<()> {
        let complete = self.unfinished.complete();
        complete.map_err(|error| self.goal.unchanged(error))
    }
    pub fn publish(self) -> io::Result<()> {
        match self.goal {
            Goal::File(replaced) => replaced.publish(self.unfinished),
            Goal::Stdout => copy(self.unfinished.into_file(), &mut io::stdout().lock()),
            Goal::Stream(stream) => copy(self.unfinished.into_file(), &mut stream.begin()?),
        }
    }
}
/// Write a complete output to where it goes.
pub(super) fn copy(mut file: File, goal: &mut impl Write) -> io::Result<()> {
    file.seek(SeekFrom::Start(0))?;
    io::copy(&mut BufReader::with_capacity(1 << 18, file), goal)?;
    goal.flush()
}

/// A pipe or a device. It is open from the start, so that a reader sees the end of a failed run.
pub(super) struct Stream(File);
impl Stream {
    /// The place for the first byte.
    pub fn begin(self) -> io::Result<File> {
        // It can be a descriptor of a file.
        if self.0.metadata().is_ok_and(|found| found.is_file()) {
            self.0.set_len(0)?;
        }
        Ok(self.0)
    }
}
pub(super) enum Goal {
    Stdout,
    Stream(Stream),
    File(Replaced),
}
impl Goal {
    pub fn at(path: &Path) -> io::Result<Self> {
        let named = |error: io::Error| {
            let text = format!("cannot write the output {}: {error}", path.display());
            io::Error::new(error.kind(), text)
        };
        let open = |path: &Path| OpenOptions::new().write(true).open(path);
        let stream = |path: &Path| open(path).map(|file| Self::Stream(Stream(file)));
        let goal = match LinkTarget::of(path).map_err(named)? {
            LinkTarget::Stdout => Ok(Self::Stdout),
            LinkTarget::Descriptor(path) => stream(&path),
            LinkTarget::Path(path) => match fs::metadata(&path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    Ok(Self::File(Replaced::absent(path)))
                }
                Ok(found) if found.is_file() => {
                    open(&path).map(|_| Self::File(Replaced::existing(path)))
                }
                // Windows says nothing about some devices.
                _ => stream(&path),
            },
        };
        goal.map_err(named)
    }
    fn unchanged(&self, error: io::Error) -> io::Error {
        match self {
            Self::File(replaced) => replaced.unchanged(&error),
            Self::Stdout | Self::Stream(_) => error,
        }
    }
}
