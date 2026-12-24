//! The thread that writes one output.
//!
//! Tasks format records in parallel; this thread only passes their bytes on. Its
//! bounded queue makes a slow reader of the output slow the run down.
use super::{
    args::Args,
    output::{Destination, OutputLimit},
};
use std::{
    io,
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    thread::JoinHandle,
};
use tokio::sync::{mpsc, oneshot};

/// Ends when the output is complete, or when every [`Writer`] of it is dropped.
pub(super) type WriterThread = JoinHandle<()>;

enum Message {
    Bytes(Vec<u8>),
    /// Everything before is written, and complete.
    Finish(oneshot::Sender<()>),
}

#[derive(Clone)]
pub(super) struct Writer {
    messages: mpsc::Sender<Message>,
    failure: Arc<Mutex<Option<io::Error>>>,
}
impl Writer {
    /// Formatted parts that can wait; each has `FormattedPart::BYTES` and at most one record.
    const QUEUE: usize = 4;

    pub fn start(
        args: &Args,
        path: Option<&Path>,
        scratch: &Path,
    ) -> io::Result<(Self, WriterThread)> {
        let mut destination = Destination::create(args, path, scratch)?;
        let mut limit = OutputLimit::new(args);
        let (messages, received) = mpsc::channel(Self::QUEUE);
        let failure = Arc::new(Mutex::new(None));
        let failed = failure.clone();
        let thread = std::thread::Builder::new()
            .name("inference-engine-output".into())
            .spawn(move || {
                let mut received = received;
                let mut write = || -> io::Result<()> {
                    while let Some(message) = received.blocking_recv() {
                        match message {
                            Message::Bytes(bytes) => limit.write(&bytes, &mut destination)?,
                            Message::Finish(done) => {
                                destination.finish()?;
                                // The run may have been abandoned.
                                let _ = done.send(());
                                return Ok(());
                            }
                        }
                    }
                    Ok(())
                };
                let result = write();
                // The queue closes after the reason is known.
                if let Err(error) = result {
                    *failed.lock().unwrap_or_else(PoisonError::into_inner) = Some(error);
                }
            })?;
        Ok((Self { messages, failure }, thread))
    }
    fn failure(&self) -> io::Error {
        let mut failure = self.failure.lock().unwrap_or_else(PoisonError::into_inner);
        let failure = failure.take();
        failure.unwrap_or_else(|| io::Error::other("the output has stopped"))
    }
    pub async fn write(&self, bytes: Vec<u8>) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let sent = self.messages.send(Message::Bytes(bytes)).await;
        sent.map_err(|_| self.failure())
    }
    pub async fn finish(&self) -> io::Result<()> {
        let (done, finished) = oneshot::channel();
        let sent = self.messages.send(Message::Finish(done)).await;
        sent.map_err(|_| self.failure())?;
        finished.await.map_err(|_| self.failure())
    }
    /// Completes with the reason when the thread stops by itself.
    pub async fn stopped(&self) -> io::Error {
        self.messages.closed().await;
        self.failure()
    }
}
