use super::args::{Args, Emit, Format};
use super::codec_io::{Blocking, complete};
use super::id::TermClass;
use rdf_line_codec::{LineSyntax, LineWriter, RdfVersion};
use std::num::NonZeroUsize;
use std::{
    fs::File,
    io::{self, BufWriter, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    rc::Rc,
};
use tempfile::NamedTempFile;

struct LimitedSink<'a> {
    writer: &'a mut BufWriter<Destination>,
    remaining: &'a mut u64,
}
impl Write for LimitedSink<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > *self.remaining {
            return Err(io::Error::other("output byte limit exceeded"));
        }
        let count = self.writer.write(bytes)?;
        *self.remaining -= count as u64;
        Ok(count)
    }
    /// The codec flushes after each record. Records are passed on by
    /// [`Output::flush`] instead, which covers all that are ready.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// One term in the dictionary's N-Triples syntax.
pub(super) struct Term {
    pub class: TermClass,
    pub text: Rc<str>,
}
impl Term {
    // Only an IRI or a blank can be the subject of an RDF triple, or name a graph.
    const fn is_resource(&self) -> bool {
        matches!(
            self.class,
            TermClass::Iri | TermClass::ContainerIri | TermClass::Blank | TermClass::Witness
        )
    }
    const fn is_iri(&self) -> bool {
        matches!(self.class, TermClass::Iri | TermClass::ContainerIri)
    }
}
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
/// What one complete output holds.
#[derive(Clone, Copy, Debug)]
pub(super) struct Written {
    pub facts: u64,
    /// Generalized tuples that RDF cannot express.
    pub omitted: u64,
    pub metadata: u64,
}
pub(super) struct Output {
    writer: BufWriter<Destination>,
    format: Format,
    emit: Emit,
    buffered: bool,
    remaining: u64,
    metadata: u64,
    emitted: u64,
    omitted: u64,
    depth: usize,
}
impl Output {
    /// The destination of the facts.
    pub fn facts(args: &Args, scratch: &Path) -> io::Result<Self> {
        let path = args.facts();
        let format = match args.output_format {
            Some(f) => f,
            None => path
                .map_or(Ok(Format::Nq), Format::from_path)
                .map_err(io::Error::other)?,
        };
        Self::create(args, path, format, scratch)
    }
    /// The file for metadata alone, if one was asked for.
    pub fn metadata_file(args: &Args, scratch: &Path) -> io::Result<Option<Self>> {
        let Some(path) = args.metadata_output.as_deref() else {
            return Ok(None);
        };
        let format = Format::from_path(path).map_err(io::Error::other)?;
        Self::create(args, Some(path), format, scratch).map(Some)
    }
    fn create(
        args: &Args,
        path: Option<&Path>,
        format: Format,
        scratch: &Path,
    ) -> io::Result<Self> {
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
            metadata: 0,
            emitted: 0,
            omitted: 0,
            depth: args.max_depth.get() as usize,
        })
    }
    pub fn accepts(&self, inferred: bool) -> bool {
        self.emit == Emit::All || (self.emit == Emit::Inferred) == inferred
    }
    pub fn record(&mut self, record: Record) -> io::Result<()> {
        let Record {
            subject,
            predicate,
            object,
            graph,
        } = record;
        if !subject.is_resource() || !predicate.is_iri() {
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
        let (s, p, o) = (subject.text, predicate.text, object.text);
        let line = match graph {
            None => format!("{s} {p} {o} .\n"),
            Some(name) => {
                if !name.is_resource() {
                    return Err(io::Error::other("invalid graph label in scratch"));
                }
                let g = name.text;
                if self.format == Format::Trig {
                    format!("{g} {{ {s} {p} {o} . }}\n")
                } else {
                    format!("{s} {p} {o} {g} .\n")
                }
            }
        };
        self.write(&line)?;
        self.emitted = self
            .emitted
            .checked_add(1)
            .ok_or_else(|| io::Error::other("output count overflow"))?;
        Ok(())
    }
    /// Write one metadata triple, in N-Triples syntax without its full stop. A
    /// format without named graphs merges it with the facts.
    pub fn metadata(&mut self, triple: &str, graph: &str) -> io::Result<()> {
        // bounded: one triple with at most one capped serialized term.
        let line = match self.format {
            Format::Nt | Format::Ttl => format!("{triple} .\n"),
            Format::Nq => format!("{triple} {graph} .\n"),
            Format::Trig => format!("{graph} {{ {triple} . }}\n"),
        };
        self.write(&line)?;
        self.metadata += 1;
        Ok(())
    }
    fn write(&mut self, line: &str) -> io::Result<()> {
        if matches!(self.format, Format::Nt | Format::Nq) {
            return self.line_record(line);
        }
        if line.len() as u64 > self.remaining {
            return Err(io::Error::other("output byte limit exceeded"));
        }
        self.writer.write_all(line.as_bytes())?;
        self.remaining -= line.len() as u64;
        Ok(())
    }
    fn line_record(&mut self, stored: &str) -> io::Result<()> {
        // The scratch dictionary holds capped syntax tokens, including its own
        // document-qualified blank labels. Convert one bounded tuple through the
        // shared model; this fixed scope preserves those identities across rows.
        let scope = iri_rfc3987::Iri::parse_owned("urn:inference-engine:scratch".to_owned())
            .map_err(|(error, _)| io::Error::other(error))?;
        let syntax = LineSyntax::new(scope.clone(), RdfVersion::V12, self.depth);
        let quad = syntax
            .parse_nquad(stored.trim_ascii_end().as_bytes())
            .map_err(io::Error::other)?
            .ok_or_else(|| io::Error::other("scratch tuple did not produce an RDF record"))?;
        let limit = NonZeroUsize::new(usize::try_from(self.remaining).map_err(io::Error::other)?)
            .ok_or_else(|| io::Error::other("output byte limit exceeded"))?;
        let sink = LimitedSink {
            writer: &mut self.writer,
            remaining: &mut self.remaining,
        };
        // Labels are already injectively qualified by input document in scratch.
        // The shared writer checks the output scope and label grammar instead of
        // expanding those labels with another encoded namespace.
        let mut writer = LineWriter::preserving_blank_node_labels(
            Blocking(sink),
            RdfVersion::V12,
            limit,
            self.depth,
            scope,
        );
        match self.format {
            Format::Nt => writer.stage_ntriple(quad.triple()),
            Format::Nq => writer.stage_nquad(&quad),
            _ => unreachable!("line writer requires a line format"),
        }
        .map_err(io::Error::other)?;
        complete(writer.flush())?.map_err(io::Error::other)
    }
    /// Pass the buffered records on, unless they are withheld until the end.
    pub fn flush(&mut self) -> io::Result<()> {
        if self.buffered {
            return Ok(());
        }
        self.writer.flush()
    }
    pub fn finish(mut self) -> io::Result<Written> {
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
        Ok(Written {
            facts: self.emitted,
            omitted: self.omitted,
            metadata: self.metadata,
        })
    }
}
