//! Ordered results of a few reads that are in progress at the same time.
use std::{
    collections::VecDeque,
    future::{Future, poll_fn},
    pin::Pin,
    task::Poll,
};

/// Reads started ahead of the one whose result is needed next.
pub(crate) const AHEAD: usize = 64;

enum Read<'a, T> {
    Started(Pin<Box<dyn Future<Output = T> + Send + 'a>>),
    Finished(T),
}

/// Overlaps the waiting time of independent reads without reordering them.
///
/// A read that waits for storage costs a round trip. Starting the next reads
/// during that time lets storage work through them without a pause. The caller
/// keeps the number of waiting reads bounded, by [`AHEAD`] or a lower limit.
pub(crate) struct Lookahead<'a, T> {
    // bounded: the caller stops starting reads at its limit.
    reads: VecDeque<Read<'a, T>>,
}
impl<'a, T> Lookahead<'a, T> {
    pub fn new() -> Self {
        Self {
            reads: VecDeque::new(),
        }
    }
    pub fn len(&self) -> usize {
        self.reads.len()
    }
    /// Run `read` until it waits for the first time, or to its end.
    pub async fn start(&mut self, read: impl Future<Output = T> + Send + 'a) {
        let mut read: Pin<Box<dyn Future<Output = T> + Send + 'a>> = Box::pin(read);
        let first = poll_fn(|context| Poll::Ready(read.as_mut().poll(context))).await;
        self.reads.push_back(match first {
            Poll::Ready(result) => Read::Finished(result),
            Poll::Pending => Read::Started(read),
        });
    }
    /// The result of the oldest read, or `None` when none was started.
    pub async fn next(&mut self) -> Option<T> {
        Some(match self.reads.pop_front()? {
            Read::Started(read) => read.await,
            Read::Finished(result) => result,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::oneshot;

    #[tokio::test]
    async fn reads_overlap_and_keep_their_order() {
        let (first, wait) = oneshot::channel::<u32>();
        let mut reads = Lookahead::new();
        reads.start(async { wait.await.unwrap() }).await;
        // This read is started, and finished, while the first one waits.
        let (started, mut second) = oneshot::channel();
        reads
            .start(async move {
                started.send(()).unwrap();
                2
            })
            .await;
        second.try_recv().unwrap();
        first.send(1).unwrap();
        assert_eq!(reads.len(), 2);
        assert_eq!(reads.next().await, Some(1));
        assert_eq!(reads.next().await, Some(2));
        assert_eq!(reads.next().await, None);
    }
}
