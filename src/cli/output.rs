//! Records in the output format, and where they go.
use super::codec_io::{Blocking, complete};
use super::id::{Id, TermClass};
use super::{
    args::{Args, Emit},
    format::Format,
};
use rdf_line_codec::{LineSyntax, LineWriter, RdfVersion};
use std::num::NonZeroUsize;
use std::{
    fs::File,
    io::{self, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

/// One term in the dictionary's N-Triples syntax.
#[derive(Clone, Copy)]
pub(super) struct Term<'a> {
    pub class: TermClass,
    pub text: &'a str,
}
impl TermClass {
    // Only an IRI or a blank can be the subject of an RDF triple, or name a graph.
    const fn is_resource(self) -> bool {
        matches!(
            self,
            TermClass::Iri | TermClass::ContainerIri | TermClass::Blank | TermClass::Witness
        )
    }
    const fn is_iri(self) -> bool {
        matches!(self, TermClass::Iri | TermClass::ContainerIri)
    }
}
impl Term<'_> {
    /// Whether the line syntax writes the text exactly as the dictionary has it.
    fn is_plain(self) -> bool {
        self.class != TermClass::Triple
            && self
                .text
                .bytes()
                .all(|byte| (0x20..0x7f).contains(&byte) && byte != b'\\')
    }
}
/// One tuple only; strings are bounded by the CLI term-size limit.
#[derive(Clone, Copy)]
pub(super) struct Record<'a> {
    pub subject: Term<'a>,
    pub predicate: Term<'a>,
    pub object: Term<'a>,
    pub graph: Option<Term<'a>>,
}
impl Record<'_> {
    /// Whether RDF has a place for each term where it is. Rules also derive others.
    pub fn is_rdf([subject, predicate, _]: &[Id; 3]) -> bool {
        subject.class().is_resource() && predicate.class().is_iri()
    }
}
pub(super) enum Destination {
    Stdout(io::Stdout),
    File(File),
    Buffered {
        file: NamedTempFile,
        path: Option<PathBuf>,
    },
}
impl Destination {
    pub fn create(args: &Args, path: Option<&Path>, scratch: &Path) -> io::Result<Self> {
        if args.buffer_output {
            let parent = path.map_or(scratch, |p| {
                p.parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new("."))
            });
            return Ok(Self::Buffered {
                file: NamedTempFile::new_in(parent)?,
                path: path.map(Path::to_owned),
            });
        }
        Ok(match path {
            Some(path) => Self::File(File::create(path)?),
            None => Self::Stdout(io::stdout()),
        })
    }
    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Self::Stdout(w) => {
                w.write_all(bytes)?;
                w.flush()
            }
            Self::File(w) => w.write_all(bytes),
            Self::Buffered { file, .. } => file.write_all(bytes),
        }
    }
    /// Publish a buffered output.
    pub fn finish(&mut self) -> io::Result<()> {
        let Self::Buffered { file, path } = self else {
            return Ok(());
        };
        file.as_file().sync_all()?;
        if let Some(path) = path {
            // Persisting takes the file by value; an empty one takes its place.
            let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
            let empty = NamedTempFile::new_in(parent.unwrap_or(Path::new(".")))?;
            let file = std::mem::replace(file, empty);
            file.persist(path).map_err(|e| e.error)?;
            return Ok(());
        }
        file.as_file_mut().seek(SeekFrom::Start(0))?;
        let mut stdout = io::stdout().lock();
        io::copy(file.as_file_mut(), &mut stdout)?;
        stdout.flush()
    }
}
/// Stops an output at a number of bytes, after its last complete line.
pub(super) struct OutputLimit(u64);
impl OutputLimit {
    pub fn new(args: &Args) -> Self {
        Self(args.max_output_bytes.get())
    }
    pub fn write(&mut self, bytes: &[u8], destination: &mut Destination) -> io::Result<()> {
        let count = bytes.len() as u64;
        if count <= self.0 {
            self.0 -= count;
            return destination.write(bytes);
        }
        let room = &bytes[..self.0 as usize];
        let end = room.iter().rposition(|byte| *byte == b'\n');
        destination.write(&bytes[..end.map_or(0, |at| at + 1)])?;
        Err(io::Error::other("output byte limit exceeded"))
    }
}

/// What a part of an output holds.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Written {
    pub facts: u64,
    /// Generalized tuples that RDF cannot express.
    pub omitted: u64,
    pub metadata: u64,
}
impl Written {
    pub fn add(&mut self, other: Self) {
        self.facts += other.facts;
        self.omitted += other.omitted;
        self.metadata += other.metadata;
    }
}
/// How records are written.
#[derive(Clone, Copy, Debug)]
pub(super) struct Style {
    format: Format,
    emit: Emit,
    depth: usize,
}
impl Style {
    /// The style of the facts.
    pub fn facts(args: &Args) -> io::Result<Self> {
        let format = match args.output_format {
            Some(f) => f,
            None => args
                .facts()
                .map_or(Ok(Format::Nq), Format::from_path)
                .map_err(io::Error::other)?,
        };
        Ok(Self::new(args, format))
    }
    pub fn metadata_file(args: &Args, path: &Path) -> io::Result<Self> {
        let format = Format::from_path(path).map_err(io::Error::other)?;
        Ok(Self::new(args, format))
    }
    fn new(args: &Args, format: Format) -> Self {
        Self {
            format,
            emit: args.emit,
            depth: args.max_depth.get() as usize,
        }
    }
    /// The same style, for rows that are written whatever their origin.
    pub const fn for_everything(self) -> Self {
        Self {
            emit: Emit::All,
            ..self
        }
    }
    pub fn accepts(self, inferred: bool) -> bool {
        match self.emit {
            Emit::All => true,
            Emit::Asserted => !inferred,
            Emit::Inferred => inferred,
            Emit::Nothing => false,
        }
    }
}
/// Formats records into memory.
pub(super) struct Output {
    style: Style,
    pub bytes: Vec<u8>,
    pub written: Written,
}
impl Output {
    pub fn new(style: Style) -> Self {
        Self {
            style,
            bytes: Vec::new(),
            written: Written::default(),
        }
    }
    pub fn record(&mut self, record: Record<'_>) -> io::Result<()> {
        let Record {
            subject,
            predicate,
            object,
            graph,
        } = record;
        if !subject.class.is_resource() || !predicate.class.is_iri() {
            self.written.omitted += 1;
            return Ok(());
        }
        let format = self.style.format;
        if graph.is_some() && matches!(format, Format::Nt | Format::Ttl) {
            return Err(io::Error::other(
                "triple output cannot preserve named graphs; use nq or trig",
            ));
        }
        if graph.is_some_and(|name| !name.class.is_resource()) {
            return Err(io::Error::other("invalid graph label in scratch"));
        }
        let start = self.bytes.len();
        let terms = [Some(subject), Some(predicate), Some(object), graph];
        let terms = terms.into_iter().flatten();
        let trig = graph.filter(|_| format == Format::Trig);
        if let Some(name) = trig {
            self.bytes.extend_from_slice(name.text.as_bytes());
            self.bytes.extend_from_slice(b" { ");
        }
        for term in terms.clone().take(if trig.is_some() { 3 } else { 4 }) {
            self.bytes.extend_from_slice(term.text.as_bytes());
            self.bytes.push(b' ');
        }
        self.bytes
            .extend_from_slice(if trig.is_some() { b". }\n" } else { b".\n" });
        let is_line = matches!(format, Format::Nt | Format::Nq);
        if is_line && !terms.clone().all(Term::is_plain) {
            self.recode(start)?;
        }
        self.written.facts += 1;
        Ok(())
    }
    /// Write one metadata triple, in N-Triples syntax without its full stop. A
    /// format without named graphs merges it with the facts.
    pub fn metadata(&mut self, triple: &str, graph: &str) -> io::Result<()> {
        let start = self.bytes.len();
        // bounded: one triple with at most one capped serialized term.
        let line = match self.style.format {
            Format::Nt | Format::Ttl => format!("{triple} .\n"),
            Format::Nq => format!("{triple} {graph} .\n"),
            Format::Trig => format!("{graph} {{ {triple} . }}\n"),
        };
        self.bytes.extend_from_slice(line.as_bytes());
        if matches!(self.style.format, Format::Nt | Format::Nq) {
            self.recode(start)?;
        }
        self.written.metadata += 1;
        Ok(())
    }
    /// Pass the last line through the shared line syntax.
    fn recode(&mut self, start: usize) -> io::Result<()> {
        // The scratch dictionary holds capped syntax tokens, including its own
        // document-qualified blank labels. Convert one bounded tuple through the
        // shared model; this fixed scope preserves those identities across rows.
        let scope = iri_rfc3987::Iri::parse_owned("urn:inference-engine:scratch".to_owned())
            .map_err(|(error, _)| io::Error::other(error))?;
        let syntax = LineSyntax::new(scope.clone(), RdfVersion::V12, self.style.depth);
        let quad = syntax
            .parse_nquad(self.bytes[start..].trim_ascii_end())
            .map_err(io::Error::other)?
            .ok_or_else(|| io::Error::other("scratch tuple did not produce an RDF record"))?;
        self.bytes.truncate(start);
        // Labels are already injectively qualified by input document in scratch.
        // The shared writer checks the output scope and label grammar instead of
        // expanding those labels with another encoded namespace.
        let mut writer = LineWriter::preserving_blank_node_labels(
            Blocking(&mut self.bytes),
            RdfVersion::V12,
            NonZeroUsize::MAX,
            self.style.depth,
            scope,
        );
        match self.style.format {
            Format::Nt => writer.stage_ntriple(quad.triple()),
            Format::Nq => writer.stage_nquad(&quad),
            _ => unreachable!("line writer requires a line format"),
        }
        .map_err(io::Error::other)?;
        complete(writer.flush())?.map_err(io::Error::other)
    }
}
