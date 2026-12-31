//! Records in the output format, and where they go.
use super::buffered::{Buffered, Goal};
use super::codec_io::{Blocking, complete};
use super::id::TermClass;
use super::{args::Args, format::Format};
use crate::engine::delivery::{Record, Term};
use rdf_line_codec::{LineSyntax, LineWriter, RdfVersion};
use std::num::NonZeroUsize;
use std::{
    fs::File,
    io::{self, Write},
    path::Path,
};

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
pub(super) enum Destination {
    Stdout(io::Stdout),
    File(File),
    Buffered(Buffered),
    /// Called for each step.
    #[cfg(test)]
    Test(Box<dyn Fn() -> io::Result<()> + Send>),
}
impl Destination {
    pub fn create(args: &Args, path: Option<&Path>, scratch: &Path) -> io::Result<Self> {
        let goal = match path {
            Some(path) if args.holding.is_direct() => {
                return Ok(Self::File(File::create(path)?));
            }
            Some(path) => Goal::at(path)?,
            None => Goal::Stdout,
        };
        Ok(match goal {
            Goal::Stdout if !args.holding.has_all() => Self::Stdout(io::stdout()),
            Goal::Stream(stream) if !args.holding.has_all() => Self::File(stream.begin()?),
            goal => Self::Buffered(Buffered::create(goal, scratch)?),
        })
    }
    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Self::Stdout(w) => {
                w.write_all(bytes)?;
                w.flush()
            }
            Self::File(w) => w.write_all(bytes),
            Self::Buffered(w) => w.write(bytes),
            #[cfg(test)]
            Self::Test(step) => step(),
        }
    }
    /// Make a buffered output ready, so that [`Self::publish`] can hardly fail.
    pub fn complete(&self) -> io::Result<()> {
        match self {
            Self::Buffered(output) => output.complete(),
            Self::Stdout(_) | Self::File(_) => Ok(()),
            #[cfg(test)]
            Self::Test(step) => step(),
        }
    }
    pub fn publish(self) -> io::Result<()> {
        match self {
            Self::Buffered(output) => output.publish(),
            Self::Stdout(_) | Self::File(_) => Ok(()),
            #[cfg(test)]
            Self::Test(step) => step(),
        }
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

/// How records are written.
#[derive(Clone, Copy, Debug)]
pub(super) struct Style {
    format: Format,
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
            depth: args.max_depth.get() as usize,
        }
    }
}
/// Formats records into memory.
pub(super) struct Output {
    style: Style,
    pub bytes: Vec<u8>,
    /// Statements of metadata.
    pub metadata: u64,
}
impl Output {
    pub fn new(style: Style) -> Self {
        Self {
            style,
            bytes: Vec::new(),
            metadata: 0,
        }
    }
    pub fn record(&mut self, record: Record<'_>) -> io::Result<()> {
        let Record {
            subject,
            predicate,
            object,
            graph,
        } = record;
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
        Ok(())
    }
    /// Write one metadata triple, in N-Triples syntax without its full stop. A
    /// format without named graphs merges it with the facts.
    pub fn state(&mut self, triple: &str, graph: &str) -> io::Result<()> {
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
        self.metadata += 1;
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
