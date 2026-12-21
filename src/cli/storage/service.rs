//! The loop of the storage thread.
use super::{
    Statistics,
    axioms::Axioms,
    dictionary::Dictionary,
    handle::{Failure, Handle},
    quota::QuotaBackend,
    request::{Assertion, Delivery, Reading, Reply, Request},
    tables::{Progress, Tables},
    volume::Volume,
};
use crate::cli::{
    args::Args,
    datatypes::Mentions,
    finding::{Finding, FindingCounts},
    id::{GraphId, Id},
    metadata::{Metadata, Report, Statements},
    output::{Output, Record, Term},
};
use redb::{Database, ReadableTable};
use std::{
    fs::OpenOptions,
    io,
    ops::Bound,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use tempfile::TempDir;
use tokio::sync::mpsc::{self, error::TryRecvError};

/// Requests that can wait for the storage thread. A full queue suspends senders.
const QUEUE: usize = 1024;
const CACHE_BYTES: usize = 64 * 1024 * 1024;
/// Rows added in one transaction. `redb` keeps a small record in memory of each
/// page a transaction allocates; committing now and then bounds those records.
/// Tests use a small number to cross transactions with few rows.
const TRANSACTION_ROWS: u64 = if cfg!(test) { 1000 } else { 4 * 1024 * 1024 };
/// Longest time that an inferred fact stays in the output buffer while more are
/// being derived.
const OUTPUT_DELAY: Duration = Duration::from_millis(50);

/// The storage thread and its private scratch directory.
pub(in crate::cli) struct Service {
    thread: JoinHandle<()>,
}
impl Service {
    /// Start the thread. A failure to create the scratch database or the output
    /// is reported by the first use of the handle.
    pub fn start(args: Arc<Args>) -> io::Result<(Self, Handle)> {
        let (sender, requests) = mpsc::channel(QUEUE);
        let failure = Failure::default();
        let novel = Arc::new(AtomicU64::new(0));
        let handle = Handle::new(sender, novel.clone(), failure.clone());
        let thread = std::thread::Builder::new()
            .name("inference-engine-storage".into())
            .spawn(move || {
                // `requests` outlives the report, so a sender that finds the
                // channel closed also finds the reason.
                let mut requests = requests;
                if let Err(error) = Self::run(&args, novel, &mut requests) {
                    failure.record(error);
                }
            })?;
        Ok((Self { thread }, handle))
    }
    /// Wait until the thread has removed its files. Drop every handle first.
    pub fn join(self) -> io::Result<()> {
        self.thread
            .join()
            .map_err(|_| io::Error::other("scratch storage panicked"))
    }

    fn run(
        args: &Args,
        novel: Arc<AtomicU64>,
        requests: &mut mpsc::Receiver<Request>,
    ) -> io::Result<()> {
        let directory = match &args.scratch_dir {
            Some(parent) => tempfile::tempdir_in(parent)?,
            None => tempfile::tempdir()?,
        };
        let database = Self::create(directory.path(), args)?;
        let mut worker = Worker::new(args, &directory, novel)?;
        while worker.transaction(&database, requests)? == Transaction::Renew {}
        drop(database);
        directory.close()
    }
    fn create(directory: &Path, args: &Args) -> io::Result<Database> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(directory.join("reasoning.redb"))?;
        let volume = Volume::new(directory.to_owned());
        Database::builder()
            .set_cache_size(CACHE_BYTES)
            .create_with_backend(QuotaBackend::new(
                file,
                args.max_scratch_bytes.get(),
                volume,
            ))
            .map_err(io::Error::other)
    }
}

#[derive(Eq, PartialEq)]
enum Transaction {
    Renew,
    Finished,
}

/// Everything the thread keeps between transactions.
struct Worker {
    dictionary: Dictionary,
    /// State of the tables, while no transaction is open.
    progress: Option<Progress>,
    output: Option<Output>,
    /// A separate file for metadata.
    metadata: Option<Output>,
    flushed: Instant,
    reading_input: bool,
    asserted: u64,
    inferred: u64,
    max_inferred: u64,
    novel: Arc<AtomicU64>,
    findings: FindingCounts,
    axioms: Axioms,
    hidden: u64,
    /// The datatypes that all graphs mention, and those of the last graph.
    mentioned: Mentions,
    last_mentioned: (GraphId, Mentions),
}
impl Worker {
    fn new(args: &Args, directory: &TempDir, novel: Arc<AtomicU64>) -> io::Result<Self> {
        Ok(Self {
            dictionary: Dictionary::new(),
            progress: None,
            output: Some(Output::facts(args, directory.path())?),
            metadata: Output::metadata_file(args, directory.path())?,
            flushed: Instant::now(),
            reading_input: true,
            asserted: 0,
            inferred: 0,
            max_inferred: args.max_inferred.get(),
            novel,
            findings: FindingCounts::default(),
            axioms: Axioms::new(args),
            hidden: 0,
            mentioned: Mentions::default(),
            last_mentioned: (GraphId::DEFAULT, Mentions::default()),
        })
    }

    fn transaction(
        &mut self,
        database: &Database,
        requests: &mut mpsc::Receiver<Request>,
    ) -> io::Result<Transaction> {
        let transaction = database.begin_write().map_err(io::Error::other)?;
        let mut tables = Tables::open(
            &transaction,
            self.progress.take().unwrap_or_else(Progress::new),
        )?;
        let rows = self.asserted + self.inferred;
        while self.asserted + self.inferred - rows < TRANSACTION_ROWS {
            let request = match requests.try_recv() {
                Ok(request) => request,
                Err(TryRecvError::Disconnected) => {
                    return self.flush().map(|()| Transaction::Finished);
                }
                Err(TryRecvError::Empty) => {
                    // Storage has caught up with the parser, which can now wait a
                    // long time for its source.
                    if self.reading_input {
                        self.flush()?;
                    }
                    let Some(request) = requests.blocking_recv() else {
                        return self.flush().map(|()| Transaction::Finished);
                    };
                    request
                }
            };
            self.serve(&mut tables, request)?;
            if !self.reading_input && self.flushed.elapsed() >= OUTPUT_DELAY {
                self.flush()?;
            }
        }
        self.progress = Some(tables.close());
        transaction.commit().map_err(io::Error::other)?;
        Ok(Transaction::Renew)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.flushed = Instant::now();
        self.output.as_mut().map_or(Ok(()), Output::flush)
    }

    /// Answer one request. An error of a request without a reply ends the thread.
    fn serve(&mut self, tables: &mut Tables<'_>, request: Request) -> io::Result<()> {
        match request {
            Request::Assert(assertion, _permit) => self.assert(tables, &assertion)?,
            Request::InputEnd => {
                self.flush()?;
                self.reading_input = false;
            }
            Request::Insert(graph, triple, None) => {
                self.infer(tables, graph, triple)?;
            }
            Request::Insert(graph, triple, Some(reply)) => {
                Self::answer(reply, self.infer(tables, graph, triple));
            }
            Request::Contains(graph, triple, reply) => {
                Self::answer(reply, tables.contains(graph, triple));
            }
            Request::Position(reply) => Self::answer(reply, Ok(tables.end())),
            Request::Read(reading, demand) => Self::read(tables, reading, demand),
            Request::Resolve(term, reply) => {
                Self::answer(reply, self.dictionary.resolve(tables, &term));
            }
            Request::Text(id, reply) => {
                Self::answer(reply, tables.text(id).map(|text| text.as_ref().to_owned()));
            }
            Request::Components(id, reply) => {
                Self::answer(reply, self.dictionary.components(tables, id));
            }
            Request::Mentions(graph, reply) => Self::answer(
                reply,
                graph.map_or(Ok(self.mentioned), |graph| tables.mentions(graph)),
            ),
            Request::NextGraph(after, reply) => Self::answer(reply, tables.next_graph(after)),
            Request::Report(finding) => self.report(tables, finding)?,
            Request::Publish(graph, triple) => self.write(tables, graph, triple)?,
            Request::Finish(metadata, reply) => {
                Self::answer(reply, self.finish(tables, metadata.as_deref()));
            }
        }
        Ok(())
    }
    // The receiver is gone when its attempt was abandoned; nobody needs the answer.
    fn answer<T>(reply: Reply<T>, answer: io::Result<T>) {
        drop(reply.send(answer));
    }

    fn assert(&mut self, tables: &mut Tables<'_>, assertion: &Assertion) -> io::Result<()> {
        let mut triple = [Id::MIN; 3];
        for (id, term) in triple.iter_mut().zip(&assertion.triple) {
            *id = self.dictionary.resolve(tables, term)?;
        }
        let graph = match &assertion.graph {
            Some(name) => GraphId::named(self.dictionary.resolve(tables, name)?),
            None => GraphId::DEFAULT,
        };
        if tables.contains(graph, triple)? {
            return Ok(());
        }
        tables.insert(graph, triple)?;
        tables.add_graph(graph)?;
        let mentions = assertion.triple.iter().map(|term| term.mentions);
        self.mention(
            tables,
            graph,
            mentions.fold(Mentions::default(), Mentions::with),
        )?;
        self.asserted += 1;
        self.emit(tables, graph, triple, false)
    }
    fn mention(
        &mut self,
        tables: &mut Tables<'_>,
        graph: GraphId,
        mentions: Mentions,
    ) -> io::Result<()> {
        if self.last_mentioned.0 != graph {
            self.last_mentioned = (graph, tables.mentions(graph)?);
        }
        let known = self.last_mentioned.1;
        if !mentions.0.is_subset_of(known.0) {
            let mentions = known.with(mentions);
            tables.set_mentions(graph, mentions)?;
            self.last_mentioned.1 = mentions;
            self.mentioned = self.mentioned.with(mentions);
        }
        Ok(())
    }
    fn infer(
        &mut self,
        tables: &mut Tables<'_>,
        graph: GraphId,
        triple: [Id; 3],
    ) -> io::Result<bool> {
        if tables.contains(graph, triple)? {
            return Ok(false);
        }
        if self.inferred == self.max_inferred {
            return Err(io::Error::other("aggregate inferred tuple limit exceeded"));
        }
        tables.insert(graph, triple)?;
        self.inferred += 1;
        if graph == GraphId::EMPTY {
            self.axioms.learn(triple)?;
            self.hidden += 1;
        } else if self.axioms.hides(&triple) {
            self.hidden += 1;
        } else {
            self.emit(tables, graph, triple, true)?;
        }
        self.novel.fetch_add(1, Ordering::Release);
        Ok(true)
    }
    fn emit(
        &mut self,
        tables: &mut Tables<'_>,
        graph: GraphId,
        triple: [Id; 3],
        inferred: bool,
    ) -> io::Result<()> {
        if self.output.as_ref().is_some_and(|o| o.accepts(inferred)) {
            self.write(tables, graph, triple)?;
        }
        Ok(())
    }
    fn write(
        &mut self,
        tables: &mut Tables<'_>,
        graph: GraphId,
        [subject, predicate, object]: [Id; 3],
    ) -> io::Result<()> {
        let output = self.output.as_mut().ok_or_else(Self::complete)?;
        let mut term = |id: Id| -> io::Result<Term> {
            Ok(Term {
                class: id.class(),
                text: tables.text(id)?,
            })
        };
        output.record(Record {
            subject: term(subject)?,
            predicate: term(predicate)?,
            object: term(object)?,
            graph: graph.name().map(term).transpose()?,
        })
    }

    /// Deliver the demanded rows, then hand the cursor back to its reader.
    ///
    /// The reader asks only when it has room for every row and the message after
    /// them, so sending never waits. It fails when the reader is gone.
    fn read(tables: &mut Tables<'_>, reading: Reading, demand: usize) {
        let rows = reading.rows.clone();
        let last = match Self::deliver(tables, reading, demand) {
            Ok(None) => return,
            Ok(Some(last)) => Ok(last),
            Err(error) => Err(error),
        };
        drop(rows.try_send(last));
    }
    fn deliver(
        tables: &mut Tables<'_>,
        mut reading: Reading,
        demand: usize,
    ) -> io::Result<Option<Delivery>> {
        let selection = reading.selection;
        let start = reading
            .after
            .map_or(Bound::Included(selection.first), Bound::Excluded);
        let mut rows = tables
            .source(&selection, &reading.visible)?
            .range((start, Bound::Included(selection.last)))
            .map_err(io::Error::other)?;
        let mut delivered = 0;
        while delivered < demand {
            let Some(row) = rows.next() else {
                return Ok(Some(Delivery::End));
            };
            let (key, at) = row.map_err(io::Error::other)?;
            let key = key.value();
            reading.after = Some(key);
            if !reading.visible.contains(&at.value()) {
                continue;
            }
            let row = Delivery::Row(key.triple(selection.order));
            if reading.rows.try_send(Ok(row)).is_err() {
                return Ok(None);
            }
            delivered += 1;
        }
        Ok(Some(Delivery::More(reading)))
    }

    fn report(&mut self, tables: &mut Tables<'_>, finding: Finding) -> io::Result<()> {
        if tables.add_finding(finding)? {
            self.findings.add(finding.kind);
        }
        Ok(())
    }
    fn complete() -> io::Error {
        io::Error::other("the output is already complete")
    }
    fn finish(
        &mut self,
        tables: &mut Tables<'_>,
        metadata: Option<&Metadata>,
    ) -> io::Result<Statistics> {
        let mut output = self.output.take().ok_or_else(Self::complete)?;
        let mut separate = self.metadata.take();
        if let Some(metadata) = metadata {
            let destination = separate.as_mut().unwrap_or(&mut output);
            self.describe(tables, metadata, destination)?;
        }
        let separate = separate.map(Output::finish).transpose()?;
        let written = output.finish()?;
        Ok(Statistics {
            asserted: self.asserted,
            inferred: self.inferred - self.hidden,
            hidden: self.hidden,
            emitted: written.facts,
            omitted: written.omitted,
            metadata: written.metadata + separate.map_or(0, |separate| separate.metadata),
            findings: self.findings,
        })
    }
    /// Write the metadata, with one result at a time for each stored finding.
    fn describe(
        &self,
        tables: &mut Tables<'_>,
        metadata: &Metadata,
        output: &mut Output,
    ) -> io::Result<()> {
        let mut out = Statements::new(&metadata.run, output);
        metadata.describe(&mut out)?;
        if metadata.has_report() {
            let mut report = Report::start(metadata, out, self.findings.total() == 0)?;
            let mut after = None;
            while let Some(finding) = tables.next_finding(after)? {
                report.result(&finding, |term| tables.text(term))?;
                after = Some(finding);
            }
        }
        Ok(())
    }
}
