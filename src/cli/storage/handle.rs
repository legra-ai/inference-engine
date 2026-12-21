//! Asynchronous access to the storage thread.
use super::{
    request::{Assertion, Delivery, EncodedTerm, Reading, Reply, Request, Statistics},
    row::{Position, Selection},
};
use crate::cli::{
    datatypes::Mentions,
    finding::Finding,
    id::{GraphId, Id},
    metadata::Metadata,
};
use std::{
    io,
    ops::Range,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::{Semaphore, mpsc, oneshot};

/// Text of parsed statements that can wait for the storage thread.
const WAITING_TEXT: u32 = 4 * 1024 * 1024;
/// Rows of a cursor's first demand. Many probes match only a few rows.
const FIRST_DEMAND: usize = 32;
/// Rows of a long scan's later demands.
const LARGEST_DEMAND: usize = 1024;

/// Why the storage thread stopped.
#[derive(Clone, Default)]
pub(super) struct Failure(Arc<Mutex<Option<io::Error>>>);
impl Failure {
    pub fn record(&self, error: io::Error) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(error);
    }
    fn take(&self) -> io::Error {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .unwrap_or_else(|| io::Error::other("scratch storage has stopped"))
    }
}

/// A sender of requests. Requests take effect in the order they are sent.
#[derive(Clone)]
pub(in crate::cli) struct Handle {
    requests: mpsc::Sender<Request>,
    waiting_text: Arc<Semaphore>,
    novel: Arc<AtomicU64>,
    failure: Failure,
}
impl Handle {
    pub(super) fn new(
        requests: mpsc::Sender<Request>,
        novel: Arc<AtomicU64>,
        failure: Failure,
    ) -> Self {
        Self {
            requests,
            waiting_text: Arc::new(Semaphore::new(WAITING_TEXT as usize)),
            novel,
            failure,
        }
    }
    async fn send(&self, request: Request) -> io::Result<()> {
        self.requests
            .send(request)
            .await
            .map_err(|_| self.failure.take())
    }
    async fn ask<T>(&self, request: impl FnOnce(Reply<T>) -> Request) -> io::Result<T> {
        let (reply, answer) = oneshot::channel();
        self.send(request(reply)).await?;
        answer.await.map_err(|_| self.failure.take())?
    }
    /// Completes with the reason when the thread stops by itself.
    pub async fn stopped(&self) -> io::Error {
        self.requests.closed().await;
        self.failure.take()
    }

    /// Hand over one input statement as soon as there is room for its text.
    pub async fn assert(&self, assertion: Assertion) -> io::Result<()> {
        let bytes = u32::try_from(assertion.bytes()).unwrap_or(WAITING_TEXT);
        let permit = self
            .waiting_text
            .clone()
            .acquire_many_owned(bytes.min(WAITING_TEXT))
            .await
            .map_err(io::Error::other)?;
        self.send(Request::Assert(assertion, permit)).await
    }
    pub async fn end_input(&self) -> io::Result<()> {
        self.send(Request::InputEnd).await
    }
    /// Offer one inferred triple without waiting for the outcome.
    pub async fn offer(&self, graph: GraphId, triple: [Id; 3]) -> io::Result<()> {
        self.send(Request::Insert(graph, triple, None)).await
    }
    /// New inferred triples stored so far, over all graphs.
    pub fn novel(&self) -> u64 {
        self.novel.load(Ordering::Acquire)
    }
    pub async fn insert(&self, graph: GraphId, triple: [Id; 3]) -> io::Result<bool> {
        self.ask(|reply| Request::Insert(graph, triple, Some(reply)))
            .await
    }
    pub async fn contains(&self, graph: GraphId, triple: [Id; 3]) -> io::Result<bool> {
        self.ask(|reply| Request::Contains(graph, triple, reply))
            .await
    }
    /// The end of the store after every request sent before this one.
    pub async fn position(&self) -> io::Result<Position> {
        self.ask(Request::Position).await
    }
    pub async fn resolve(&self, term: EncodedTerm) -> io::Result<Id> {
        self.ask(|reply| Request::Resolve(term, reply)).await
    }
    pub async fn text(&self, id: Id) -> io::Result<String> {
        self.ask(|reply| Request::Text(id, reply)).await
    }
    pub async fn components(&self, id: Id) -> io::Result<[Id; 3]> {
        self.ask(|reply| Request::Components(id, reply)).await
    }
    /// The datatypes that one graph mentions, or all graphs together.
    pub async fn mentions(&self, graph: Option<GraphId>) -> io::Result<Mentions> {
        self.ask(|reply| Request::Mentions(graph, reply)).await
    }
    pub async fn next_graph(&self, after: Option<GraphId>) -> io::Result<Option<GraphId>> {
        self.ask(|reply| Request::NextGraph(after, reply)).await
    }
    /// Keep one finding, unless it is known.
    pub async fn report(&self, finding: Finding) -> io::Result<()> {
        self.send(Request::Report(finding)).await
    }
    /// Write one stored triple to the output, whatever its origin.
    pub async fn publish(&self, graph: GraphId, triple: [Id; 3]) -> io::Result<()> {
        self.send(Request::Publish(graph, triple)).await
    }
    /// Write the metadata, if any, and complete the output.
    pub async fn finish(&self, metadata: Option<Metadata>) -> io::Result<Statistics> {
        self.ask(|reply| Request::Finish(metadata.map(Box::new), reply))
            .await
    }
    /// Start streaming the selected rows that are stored at `visible` positions.
    pub async fn read(
        &self,
        selection: Selection,
        visible: Range<Position>,
    ) -> io::Result<RowStream> {
        let (rows, received) = mpsc::channel(LARGEST_DEMAND + 1);
        let reading = Reading {
            selection,
            visible,
            after: None,
            rows,
        };
        self.send(Request::Read(reading, FIRST_DEMAND)).await?;
        Ok(RowStream {
            storage: self.clone(),
            received,
            demand: FIRST_DEMAND,
            ended: false,
        })
    }
}

/// Rows in index order. Storage reads ahead by the demanded rows only.
pub(in crate::cli) struct RowStream {
    storage: Handle,
    // bounded: LARGEST_DEMAND rows and the message that follows them.
    received: mpsc::Receiver<io::Result<Delivery>>,
    demand: usize,
    ended: bool,
}
impl RowStream {
    pub async fn next(&mut self) -> io::Result<Option<[Id; 3]>> {
        while !self.ended {
            match self.received.recv().await {
                Some(Ok(Delivery::Row(row))) => return Ok(Some(row)),
                Some(Ok(Delivery::More(reading))) => {
                    self.demand = (self.demand * 4).min(LARGEST_DEMAND);
                    self.storage
                        .send(Request::Read(reading, self.demand))
                        .await?;
                }
                Some(Ok(Delivery::End)) => self.ended = true,
                Some(Err(error)) => return Err(error),
                None => return Err(self.storage.failure.take()),
            }
        }
        Ok(None)
    }
}
