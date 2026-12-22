//! Work that is divided over the workers.
use std::io;
use tokio::task::{JoinHandle, JoinSet};

/// Runs a task for each item, some at a time. The tasks end with this.
pub(super) struct Tasks<I, S, T> {
    items: I,
    start: S,
    most: usize,
    // bounded: `most` tasks.
    running: JoinSet<io::Result<T>>,
}
impl<I, S, F, T> Tasks<I, S, T>
where
    I: Iterator,
    S: Fn(I::Item) -> F,
    F: Future<Output = io::Result<T>> + Send + 'static,
    T: Send + 'static,
{
    pub fn new(most: usize, items: I, start: S) -> Self {
        Self {
            items,
            start,
            most,
            running: JoinSet::new(),
        }
    }
    /// The next result, in any order. `None` when all tasks are done.
    pub async fn next(&mut self) -> io::Result<Option<T>> {
        while self.running.len() < self.most
            && let Some(item) = self.items.next()
        {
            self.running.spawn((self.start)(item));
        }
        let result = self.running.join_next().await;
        result.transpose().map_err(io::Error::other)?.transpose()
    }
}

/// A task that ends when nobody waits for it any more.
pub(super) struct Running<T>(pub JoinHandle<io::Result<T>>);
impl<T> Running<T> {
    pub async fn end(mut self) -> io::Result<T> {
        (&mut self.0).await.map_err(io::Error::other)?
    }
}
impl<T> Drop for Running<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}
