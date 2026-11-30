use super::args::{Args, Emit, Format};
use std::{
    fs::File,
    io::{self, BufWriter, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub(super) type Term = (u8, String);
/// One tuple only; strings are bounded by the CLI term-size limit.
pub(super) struct Record {
    pub subject: Term,
    pub predicate: Term,
    pub object: Term,
    pub graph: Option<Term>,
}
enum Destination {
    Stdout(io::Stdout),
    File(File),
    Buffered {
        file: NamedTempFile,
        path: Option<PathBuf>,
    },
}
impl Destination {
    fn writer(&mut self) -> &mut dyn Write {
        match self {
            Self::Stdout(w) => w,
            Self::File(w) => w,
            Self::Buffered { file, .. } => file.as_file_mut(),
        }
    }
}
impl Write for Destination {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.writer().write(data)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.writer().flush()
    }
}
pub(super) struct Output {
    writer: BufWriter<Destination>,
    format: Format,
    emit: Emit,
    buffered: bool,
    remaining: u64,
    emitted: u64,
    omitted: u64,
}
impl Output {
    pub fn create(args: &Args, scratch: &Path) -> io::Result<Self> {
        let path = args.output.as_deref().filter(|p| *p != Path::new("-"));
        let format = match args.output_format {
            Some(f) => f,
            None => path
                .map_or(Ok(Format::Nq), Format::from_path)
                .map_err(io::Error::other)?,
        };
        let destination = if args.buffer_output {
            let parent = path.map_or(scratch, |p| {
                p.parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new("."))
            });
            Destination::Buffered {
                file: NamedTempFile::new_in(parent)?,
                path: path.map(Path::to_owned),
            }
        } else {
            match path {
                Some(path) => Destination::File(File::create(path)?),
                None => Destination::Stdout(io::stdout()),
            }
        };
        Ok(Self {
            // bounded: fixed output buffer, independent of graph size.
            writer: BufWriter::with_capacity(64 * 1024, destination),
            format,
            emit: args.emit,
            buffered: args.buffer_output,
            remaining: args.max_output_bytes.get(),
            emitted: 0,
            omitted: 0,
        })
    }
    pub fn accepts(&self, inferred: bool) -> bool {
        self.emit == Emit::All || (self.emit == Emit::Inferred) == inferred
    }
    pub fn record(&mut self, record: Record) -> io::Result<()> {
        let Record {
            subject: (sk, s),
            predicate: (pk, p),
            object: (_, o),
            graph,
        } = record;
        if !matches!(sk, 1 | 2) || pk != 1 {
            self.omitted = self
                .omitted
                .checked_add(1)
                .ok_or_else(|| io::Error::other("omission count overflow"))?;
            return Ok(());
        }
        if graph.is_some() && matches!(self.format, Format::Nt | Format::Ttl) {
            return Err(io::Error::other(
                "triple output cannot preserve named graphs; use nq or trig",
            ));
        }
        // bounded: one record with at most four capped serialized terms.
        let line = match graph {
            None => format!("{s} {p} {o} .\n"),
            Some((kind, g)) => {
                if !matches!(kind, 1 | 2) {
                    return Err(io::Error::other("invalid graph label in scratch"));
                }
                if self.format == Format::Trig {
                    format!("{g} {{ {s} {p} {o} . }}\n")
                } else {
                    format!("{s} {p} {o} {g} .\n")
                }
            }
        };
        if line.len() as u64 > self.remaining {
            return Err(io::Error::other("output byte limit exceeded"));
        }
        self.writer.write_all(line.as_bytes())?;
        self.remaining -= line.len() as u64;
        if !self.buffered {
            self.writer.flush()?;
        }
        self.emitted = self
            .emitted
            .checked_add(1)
            .ok_or_else(|| io::Error::other("output count overflow"))?;
        Ok(())
    }
    pub fn finish(mut self) -> io::Result<(u64, u64)> {
        self.writer.flush()?;
        let destination = self.writer.into_inner().map_err(|e| e.into_error())?;
        if let Destination::Buffered { mut file, path } = destination {
            file.as_file().sync_all()?;
            if let Some(path) = path {
                file.persist(path).map_err(|e| e.error)?;
            } else {
                file.as_file_mut().seek(SeekFrom::Start(0))?;
                let mut stdout = io::stdout().lock();
                io::copy(file.as_file_mut(), &mut stdout)?;
                stdout.flush()?;
            }
        }
        Ok((self.emitted, self.omitted))
    }
}
