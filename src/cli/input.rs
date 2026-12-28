//! Reads the input files on a thread of their own, and parses them on the workers.
use super::{
    args::Args,
    base::{DocumentBase, InputRoot},
    codec_io::{Blocking, complete},
    format::Format,
    lines::LineParser,
    mark::after_mark,
    metadata::{DocumentKind, Fingerprint, Input, SourceFile},
    store::{Batch, EncodedTerm, Handle, LoadError},
    work::Work,
};
use crate::engine::rdf::BlankLabels;
use iri_rfc3987::Iri;
use rdf_structural_model::{DatasetItem, GraphName, Subject, Triple};
use rdf_turtle_codec::{MemoryBudget, RdfVersion, ReadLimits, Syntax, TurtleReader};
use std::{
    cell::RefCell,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::{
    io::AsyncRead,
    runtime::Handle as Runtime,
    sync::{mpsc, oneshot},
    task::JoinHandle,
};
type Batches = mpsc::Sender<JoinHandle<Batch>>;

/// Reads one document within the limits, and describes its bytes.
pub(super) struct LimitedReader<'a> {
    inner: Box<dyn Read>,
    document: u64,
    total: &'a mut u64,
    fingerprint: Fingerprint,
}
impl<'a> LimitedReader<'a> {
    /// At most `document` bytes, which count for the `total` that all have together.
    pub fn new(
        inner: Box<dyn Read>,
        document: u64,
        total: &'a mut u64,
        fingerprint: Fingerprint,
    ) -> Self {
        Self {
            inner,
            document,
            total,
            fingerprint,
        }
    }
    pub fn into_fingerprint(self) -> Fingerprint {
        self.fingerprint
    }
}
impl Read for LimitedReader<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let max = (out.len() as u64).min(self.document).min(*self.total) as usize;
        if max == 0 {
            let mut byte = [0];
            return if self.inner.read(&mut byte)? == 0 {
                Ok(0)
            } else {
                Err(io::Error::other("input/document byte limit exceeded"))
            };
        }
        let n = self.inner.read(&mut out[..max])?;
        self.document -= n as u64;
        *self.total -= n as u64;
        self.fingerprint.update(&out[..n]);
        Ok(n)
    }
}
/// Collects the statements of one input.
pub(super) struct Statements<'a> {
    pub args: &'a Args,
    pub scope: usize,
    pub batch: Batch,
}
impl Statements<'_> {
    pub fn state(&mut self, triple: &Triple<&str>, graph: &GraphName<&str>) -> io::Result<()> {
        let labels = BlankLabels::Input(self.scope);
        let limits = self.args.term_limits();
        let subject = EncodedTerm::of_subject(triple.subject(), labels, limits.text)?;
        let predicate = EncodedTerm::of_iri(*triple.predicate(), limits.text)?;
        let object = EncodedTerm::new(triple.object(), labels, limits)?;
        let triple = [
            self.batch.encoded(&subject)?,
            self.batch.encoded(&predicate)?,
            self.batch.encoded(&object)?,
        ];
        let graph = match graph {
            GraphName::Default => None,
            GraphName::Iri(iri) => Some(Subject::Iri(*iri)),
            GraphName::BlankNode(node) => Some(Subject::BlankNode(node.clone())),
            GraphName::Extension(never) => match *never {},
        };
        let graph = graph.map(|name| EncodedTerm::of_subject(&name, labels, limits.text));
        let graph = graph.transpose()?;
        let graph = graph.map(|name| self.batch.encoded(&name)).transpose()?;
        self.batch.state(triple, graph);
        Ok(())
    }
}

/// Reads the inputs on a thread of its own and parses them on the workers.
pub(super) struct Loader {
    pub storage: Handle,
    pub work: Arc<Work>,
    /// The number of the first input, which its blank nodes have in their labels.
    pub first_scope: usize,
    pub args: Arc<Args>,
}
impl Loader {
    /// Bytes of lines that one task parses.
    const PART: usize = 512 * 1024;
    /// Statements of another format that are stored together.
    const ROWS: usize = 8 * 1024;

    /// Store every input, and describe them.
    ///
    /// Reading an open pipe blocks for as long as its writer likes. The thread is
    /// therefore not joined: when the run fails first, it ends at its next read.
    pub async fn load(self) -> anyhow::Result<Vec<Input>> {
        // bounded: a few parts for each worker.
        let (batches, parsed) = mpsc::channel(self.storage.workers() + 1);
        let (done, inputs) = oneshot::channel();
        let storage = self.storage.clone();
        let runtime = Runtime::current();
        std::thread::Builder::new()
            .name("inference-engine-input".into())
            .spawn(move || {
                match self.read(&batches, &runtime) {
                    // Nobody waits for the result of a run that already failed.
                    Ok(inputs) => drop(done.send(inputs)),
                    Err(error) => {
                        let mut batch = self.storage.batch();
                        batch.fail(error);
                        drop(batches.blocking_send(runtime.spawn(async { batch })));
                    }
                }
            })?;
        storage.load(parsed).await.map_err(|error| match error {
            LoadError::Source(error) => anyhow::Error::from_boxed(error),
            LoadError::Storage(error) => error.into(),
        })?;
        inputs
            .await
            .map_err(|_| anyhow::anyhow!("the input parser panicked"))
    }

    fn read(&self, batches: &Batches, runtime: &Runtime) -> anyhow::Result<Vec<Input>> {
        if self.args.inputs.len() > 1024 {
            anyhow::bail!("input file count exceeds 1024");
        }
        // bounded: the input count checked above.
        let mut inputs = Vec::with_capacity(self.args.inputs.len());
        let mut total = self.args.max_input_bytes.get();
        let root = InputRoot::new(self.args.inputs.iter().map(PathBuf::as_path));
        for (scope, path) in (self.first_scope..).zip(&self.args.inputs) {
            use anyhow::Context;
            let input = self
                .read_one(path, &root, scope, &mut total, batches, runtime)
                .with_context(|| format!("reading {}", path.display()))?;
            inputs.push(input);
        }
        Ok(inputs)
    }

    fn read_one(
        &self,
        path: &Path,
        root: &InputRoot,
        scope: usize,
        total: &mut u64,
        batches: &Batches,
        runtime: &Runtime,
    ) -> anyhow::Result<Input> {
        let stdin = path == Path::new("-");
        let format = match self.args.input_format {
            Some(f) => f,
            None if stdin => Format::Nq,
            None => Format::from_path(path)?,
        };
        let file = match stdin {
            true => None,
            false => SourceFile::open(path, self.args.record_paths)?,
        };
        let reader: Box<dyn Read> = if stdin {
            Box::new(io::stdin())
        } else {
            Box::new(File::open(path)?)
        };
        let limit = self.args.max_document_bytes.get();
        let fingerprint = Fingerprint::new(file.as_ref());
        let mut reader = LimitedReader::new(reader, limit, total, fingerprint);
        if let Some(syntax) = format.document() {
            let base = self.args.base.as_ref();
            let base = match stdin {
                true => DocumentBase::stdin(base),
                false => DocumentBase::of(path, root, base, self.args.record_paths)?,
            };
            let document = Document {
                base,
                syntax,
                scope,
                is_file: file.is_some(),
            };
            self.read_document(&mut reader, &document, batches, runtime)?;
        } else {
            let parser = LineParser::new(self.args.clone(), format, scope)?;
            let parts = Parts {
                loader: self,
                parser: Arc::new(parser),
                path: path.display().to_string().into(),
                batches,
                runtime,
            };
            parts.read(after_mark(&mut reader)?)?;
        }
        // The checksum covers every byte, also those after the last statement.
        io::copy(&mut reader, &mut io::sink())?;
        let read = reader.into_fingerprint();
        let iri = self.args.distribution(path).map(|name| name.iri().clone());
        Ok(Input::new(file, DocumentKind::Data(format), read, iri)?)
    }
    fn read_document(
        &self,
        source: impl Read + Unpin,
        document: &Document,
        batches: &Batches,
        runtime: &Runtime,
    ) -> anyhow::Result<()> {
        // A pipe can stay silent for long; what was read before then goes on.
        let is_file = document.is_file;
        let statements = || Statements {
            args: &self.args,
            scope: document.scope,
            batch: self.storage.batch(),
        };
        let shared = RefCell::new(statements());
        let pass_on = |least: usize| -> io::Result<()> {
            if shared.borrow().batch.rows() < least {
                return Ok(());
            }
            let batch = shared.replace(statements()).batch;
            self.work.steps(batch.rows() as u64)?;
            let sent = batches.blocking_send(runtime.spawn(async { batch }));
            sent.map_err(|_| io::Error::other("the run has stopped"))
        };
        let source = Announced {
            reader: source,
            before: || pass_on(if is_file { Self::ROWS } else { 1 }),
        };
        let mut reader = document.reader(Blocking(source), &self.args)?;
        let mut read = || -> anyhow::Result<()> {
            loop {
                let item = match complete(reader.lend_item())? {
                    Ok(Some(item)) => item.item(),
                    Ok(None) => return Ok(()),
                    Err(error) => {
                        return Err(document.base.explain(error, reader.error_position()));
                    }
                };
                // A graph without statements has nothing to reason over.
                if let DatasetItem::Quad(quad) = item {
                    let mut statements = shared.borrow_mut();
                    statements.state(quad.triple(), quad.graph())?;
                    drop(statements);
                    pass_on(Self::ROWS)?;
                }
            }
        };
        let result = read();
        pass_on(1)?;
        result
    }
}
/// How to parse one Turtle or TriG document.
struct Document {
    base: DocumentBase,
    syntax: Syntax,
    /// The place of the input on the command line.
    scope: usize,
    /// A regular file, as opposed to a pipe that can stay silent for long.
    is_file: bool,
}
impl Document {
    /// Bytes that are read together.
    const WINDOW: MemoryBudget = MemoryBudget::new(64 * 1024);
    /// Prefixes that a document can declare. It bounds memory, as the other limits do.
    const PREFIXES: usize = 1024 * 1024;

    fn reader<R: AsyncRead + Unpin>(
        &self,
        source: R,
        args: &Args,
    ) -> anyhow::Result<TurtleReader<R>> {
        let scope = Iri::parse_owned(format!("urn:inference-engine:input:{}", self.scope))
            .map_err(|(error, _)| error)?;
        let limits = ReadLimits {
            token_bytes: args.max_term_bytes,
            prefixes: Self::PREFIXES,
        };
        let reader = TurtleReader::new(source, self.syntax, RdfVersion::V12, scope, limits)
            .with_memory_budget(Self::WINDOW)?
            .with_triple_nesting_limit(args.max_depth.get() as usize);
        Ok(match self.base.parsed()? {
            Some(base) => reader.with_base(base)?,
            None => reader,
        })
    }
}
/// Calls a function before each read, which can wait.
struct Announced<R, F> {
    reader: R,
    before: F,
}
impl<R: Read, F: FnMut() -> io::Result<()>> Read for Announced<R, F> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        (self.before)()?;
        self.reader.read(out)
    }
}

/// Cuts one line document into parts and has them parsed in parallel, in order.
struct Parts<'a> {
    loader: &'a Loader,
    parser: Arc<LineParser>,
    path: Arc<str>,
    batches: &'a Batches,
    runtime: &'a Runtime,
}
impl Parts<'_> {
    fn read(&self, mut reader: impl Read) -> anyhow::Result<()> {
        let limit = self.loader.args.max_line_bytes().get();
        let is_end = |byte: &u8| matches!(byte, b'\n' | b'\r');
        // bounded: one part, or one line of at most `limit` bytes.
        let mut lines: Vec<u8> = Vec::new();
        loop {
            let start = lines.len();
            lines.resize(start.max(Loader::PART / 2) + Loader::PART / 2, 0);
            let read = loop {
                match reader.read(&mut lines[start..]) {
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    read => break read,
                }
            };
            let count = *read.as_ref().unwrap_or(&0);
            lines.truncate(start + count);
            if count == 0 {
                self.parse(lines)?;
                return read.map(|_| ()).map_err(Into::into);
            }
            let Some(end) = lines[start..].iter().rposition(is_end) else {
                if lines.len() > limit {
                    anyhow::bail!("line exceeds {limit} bytes");
                }
                continue;
            };
            // A short read is one from a pipe, whose next bytes can take long.
            let rest = lines.split_off(start + end + 1);
            self.parse(std::mem::replace(&mut lines, rest))?;
        }
    }
    fn parse(&self, lines: Vec<u8>) -> io::Result<()> {
        if lines.is_empty() {
            return Ok(());
        }
        let (parser, path) = (self.parser.clone(), self.path.clone());
        let (work, batch) = (self.loader.work.clone(), self.loader.storage.batch());
        let task = self.runtime.spawn(async move {
            let mut batch = parser.parse(&lines, batch);
            if let Err(error) = work.steps(batch.rows() as u64) {
                batch.fail(error);
            }
            batch.explain(|error| {
                let error = anyhow::Error::from_boxed(error);
                error.context(format!("reading {path}")).into()
            });
            batch
        });
        let sent = self.batches.blocking_send(task);
        sent.map_err(|_| io::Error::other("the run has stopped"))
    }
}
