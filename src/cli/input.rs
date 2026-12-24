//! Reads the input files on a thread of their own, and parses them on the workers.
use super::{
    args::Args,
    base::{DocumentBase, InputRoot},
    format::Format,
    lines::LineParser,
    metadata::{DocumentKind, Fingerprint, Input, SourceFile},
    store::{Batch, EncodedTerm, Handle},
    work::Work,
};
use oxrdf::{BlankNode, GraphName, NamedOrBlankNode, Quad, Term};
use oxrdfio::RdfParser;
use std::{
    cell::RefCell,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::{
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
fn blank(b: BlankNode, scope: usize) -> io::Result<BlankNode> {
    BlankNode::new(format!("input{scope}_{}", b.as_str())).map_err(io::Error::other)
}
fn subject(s: NamedOrBlankNode, scope: usize) -> io::Result<NamedOrBlankNode> {
    Ok(match s {
        NamedOrBlankNode::NamedNode(n) => n.into(),
        NamedOrBlankNode::BlankNode(b) => blank(b, scope)?.into(),
    })
}
fn object(t: Term, scope: usize, depth: u32, max: u32) -> io::Result<Term> {
    Ok(match t {
        Term::BlankNode(b) => blank(b, scope)?.into(),
        Term::Triple(mut t) => {
            if depth == max {
                return Err(io::Error::other("triple-term depth limit exceeded"));
            }
            t.subject = subject(t.subject, scope)?;
            t.object = object(t.object, scope, depth + 1, max)?;
            Term::Triple(t)
        }
        t => t,
    })
}
fn scoped(mut q: Quad, scope: usize, max: u32) -> io::Result<Quad> {
    q.subject = subject(q.subject, scope)?;
    q.object = object(q.object, scope, 0, max)?;
    if let GraphName::BlankNode(b) = q.graph_name {
        q.graph_name = blank(b, scope)?.into();
    }
    Ok(q)
}

/// Collects the statements of one input.
pub(super) struct Statements<'a> {
    pub args: &'a Args,
    pub scope: usize,
    pub batch: Batch,
}
impl Statements<'_> {
    pub fn state(&mut self, quad: Quad) -> io::Result<()> {
        let quad = scoped(quad, self.scope, self.args.max_depth.get())?;
        let graph = match quad.graph_name {
            GraphName::DefaultGraph => None,
            GraphName::NamedNode(n) => Some(Term::from(n)),
            GraphName::BlankNode(b) => Some(Term::from(b)),
        };
        let mut encode = |term: Term| {
            let term = EncodedTerm::new(&term, self.args.term_limits())?;
            self.batch.encoded(&term)
        };
        let triple = [
            encode(quad.subject.into())?,
            encode(quad.predicate.into())?,
            encode(quad.object)?,
        ];
        let graph = graph.map(encode).transpose()?;
        self.batch.state(triple, graph);
        Ok(())
    }
}

/// Reads the inputs on a thread of its own and parses them on the workers.
pub(super) struct Loader {
    pub storage: Handle,
    pub work: Arc<Work>,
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
        storage.load(parsed).await?;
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
        for (scope, path) in self.args.inputs.iter().enumerate() {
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
        if matches!(format, Format::Nt | Format::Nq) {
            let parser = LineParser::new(self.args.clone(), format, scope)?;
            let parts = Parts {
                loader: self,
                parser: Arc::new(parser),
                path: path.display().to_string().into(),
                batches,
                runtime,
            };
            parts.read(&mut reader)?;
        } else {
            let base = self.args.base.as_ref();
            let base = match stdin {
                true => DocumentBase::stdin(base),
                false => DocumentBase::of(path, root, base, self.args.record_paths)?,
            };
            let is_file = file.is_some();
            let document = Document { base, is_file };
            self.read_document(&mut reader, &document, format, scope, batches, runtime)?;
        }
        // The checksum covers every byte, also those after the last statement.
        io::copy(&mut reader, &mut io::sink())?;
        let read = reader.into_fingerprint();
        let iri = self.args.distribution(path).map(|name| name.iri().clone());
        Ok(Input::new(file, DocumentKind::Data(format), read, iri)?)
    }
    fn read_document(
        &self,
        reader: impl Read,
        document: &Document,
        format: Format,
        scope: usize,
        batches: &Batches,
        runtime: &Runtime,
    ) -> anyhow::Result<()> {
        let parser = document.base.apply(RdfParser::from_format(format.rdf()))?;
        // A pipe can stay silent for long; what was read before then goes on.
        let is_file = document.is_file;
        let statements = || Statements {
            args: &self.args,
            scope,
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
        let reader = Announced {
            reader,
            before: || pass_on(if is_file { Self::ROWS } else { 1 }),
        };
        // No rename_blank_nodes HashMap: scope labels directly, including nested/graph blanks.
        let read = || -> anyhow::Result<()> {
            for quad in parser.for_reader(reader) {
                let quad = quad.map_err(|error| document.base.explain(error))?;
                shared.borrow_mut().state(quad)?;
                pass_on(Self::ROWS)?;
            }
            Ok(())
        };
        let result = read();
        pass_on(1)?;
        result
    }
}
/// How to parse one Turtle or TriG document.
struct Document {
    base: DocumentBase,
    /// A regular file, as opposed to a pipe that can stay silent for long.
    is_file: bool,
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
    fn read(&self, reader: &mut LimitedReader<'_>) -> anyhow::Result<()> {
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
                batch.fail(error.into());
            }
            batch.explain(|error| error.context(format!("reading {path}")));
            batch
        });
        let sent = self.batches.blocking_send(task);
        sent.map_err(|_| io::Error::other("the run has stopped"))
    }
}
