//! Reads and parses the input files on a thread of their own.
use super::{
    args::{Args, Format},
    metadata::{Fingerprint, Input},
    storage::{Assertion, EncodedTerm, Handle},
    work::Work,
};
use oxrdf::{BlankNode, GraphName, NamedOrBlankNode, Quad, Term};
use oxrdfio::RdfParser;
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
    sync::Arc,
};
use tokio::sync::oneshot;
struct LimitedReader<'a> {
    inner: Box<dyn Read>,
    document: u64,
    total: &'a mut u64,
    fingerprint: Fingerprint,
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

/// Turns parsed statements into storage requests, one at a time.
pub(super) struct Loader {
    pub storage: Handle,
    pub work: Arc<Work>,
    pub args: Arc<Args>,
}
impl Loader {
    /// Read every input on a new thread. The descriptions of the inputs arrive
    /// after the last statement was handed to storage.
    ///
    /// Reading an open pipe blocks for as long as its writer likes. The thread is
    /// therefore not joined: when the run fails first, it ends at its next read.
    pub fn start(self) -> io::Result<oneshot::Receiver<anyhow::Result<Vec<Input>>>> {
        let (done, result) = oneshot::channel();
        std::thread::Builder::new()
            .name("inference-engine-input".into())
            .spawn(move || {
                let loaded = tokio::runtime::Builder::new_current_thread()
                    .build()
                    .map_err(anyhow::Error::from)
                    .and_then(|runtime| runtime.block_on(self.load()));
                // Nobody waits for the result of a run that already failed.
                drop(done.send(loaded));
            })?;
        Ok(result)
    }

    async fn load(&self) -> anyhow::Result<Vec<Input>> {
        if self.args.inputs.len() > 1024 {
            anyhow::bail!("input file count exceeds 1024");
        }
        // bounded: the input count checked above.
        let mut inputs = Vec::with_capacity(self.args.inputs.len());
        let mut total = self.args.max_input_bytes.get();
        for (scope, path) in self.args.inputs.iter().enumerate() {
            use anyhow::Context;
            let input = self
                .load_one(path, scope, &mut total)
                .await
                .with_context(|| format!("reading {}", path.display()))?;
            inputs.push(input);
        }
        self.storage.end_input().await?;
        Ok(inputs)
    }

    async fn load_one(&self, path: &Path, scope: usize, total: &mut u64) -> anyhow::Result<Input> {
        let stdin = path == Path::new("-");
        let format = match self.args.input_format {
            Some(f) => f,
            None if stdin => Format::Nq,
            None => Format::from_path(path)?,
        };
        let reader: Box<dyn Read> = if stdin {
            Box::new(io::stdin())
        } else {
            Box::new(File::open(path)?)
        };
        let mut reader = LimitedReader {
            inner: reader,
            document: self.args.max_document_bytes.get(),
            total,
            fingerprint: Fingerprint::default(),
        };
        if matches!(format, Format::Nt | Format::Nq) {
            super::lines::load(self, &mut reader, format, scope).await?;
        } else {
            self.load_document(&mut reader, (!stdin).then_some(path), format, scope)
                .await?;
        }
        // The checksum covers every byte, also those after the last statement.
        io::copy(&mut reader, &mut io::sink())?;
        let read = reader.fingerprint;
        Ok(Input::new((!stdin).then_some(path), format, read)?)
    }
    async fn load_document(
        &self,
        reader: impl Read,
        path: Option<&Path>,
        format: Format,
        scope: usize,
    ) -> anyhow::Result<()> {
        let mut parser = RdfParser::from_format(format.rdf());
        if let Some(path) = path {
            let absolute = path.canonicalize()?;
            let base = url::Url::from_file_path(absolute)
                .map_err(|_| io::Error::other("input path cannot be represented as a file IRI"))?;
            parser = parser.with_base_iri(base.to_string())?;
        }
        // No rename_blank_nodes HashMap: scope labels directly, including nested/graph blanks.
        for quad in parser.for_reader(reader) {
            self.store(quad?, scope).await?;
        }
        Ok(())
    }

    /// Hand one statement to storage, suspending while its queue is full.
    pub async fn store(&self, quad: Quad, scope: usize) -> io::Result<()> {
        self.work.step()?;
        let quad = scoped(quad, scope, self.args.max_depth.get())?;
        let graph = match quad.graph_name {
            GraphName::DefaultGraph => None,
            GraphName::NamedNode(n) => Some(Term::from(n)),
            GraphName::BlankNode(b) => Some(Term::from(b)),
        };
        let encode = |term: Term| EncodedTerm::new(&term, self.args.max_term_bytes.get());
        self.storage
            .assert(Assertion {
                triple: [
                    encode(quad.subject.into())?,
                    encode(quad.predicate.into())?,
                    encode(quad.object)?,
                ],
                graph: graph.map(encode).transpose()?,
            })
            .await
    }
}
