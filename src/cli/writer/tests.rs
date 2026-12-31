//! What a waiting task learns when the thread ends.
use super::*;
use crate::cli::check::Purpose;
use std::{future::poll_fn, pin::pin, task::Poll};

const REASON: &str = "the disk is full";

/// Holds the thread up between the end of its work and what comes after that.
struct Held {
    reached: Option<oneshot::Sender<()>>,
    go_on: std::sync::mpsc::Receiver<()>,
}
impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.reached.take().unwrap().send(());
        // It also goes on when the test has failed.
        let _ = self.go_on.recv();
    }
}
fn writer(step: impl Fn() -> io::Result<()> + Send + 'static) -> (Writer, WriterThread) {
    let args = Purpose::Infer.parse(Vec::new()).unwrap();
    Writer::run(Destination::Test(Box::new(step)), OutputLimit::new(&args)).unwrap()
}
/// What `complete` says when the thread is held up on its way out.
async fn reason_of(end: impl Fn() -> io::Result<()> + Send + 'static) -> String {
    let (reached, held) = oneshot::channel();
    let (go_on, wait) = std::sync::mpsc::channel();
    let guard = Held {
        reached: Some(reached),
        go_on: wait,
    };
    let (writer, _thread) = writer(move || {
        let _ = &guard;
        end()
    });
    let mut asked = pin!(writer.complete());
    tokio::select! {
        biased;
        result = &mut asked => panic!("the thread is not at its end: {result:?}"),
        reached = held => reached.unwrap(),
    }
    // The thread has given up the request and has not said why.
    let early = poll_fn(|context| Poll::Ready(asked.as_mut().poll(context))).await;
    drop(go_on);
    match early {
        Poll::Ready(result) => result,
        Poll::Pending => asked.await,
    }
    .unwrap_err()
    .to_string()
}

#[tokio::test]
async fn nobody_sees_the_end_before_the_reason() {
    let reason = reason_of(|| Err(io::Error::other(REASON))).await;
    assert_eq!(reason, REASON);
}
#[tokio::test]
async fn a_panic_is_a_reason_too() {
    let reason = reason_of(|| panic!("for this test")).await;
    assert_eq!(reason, "the output thread panicked");
}
#[tokio::test]
async fn everybody_who_asks_gets_the_reason() {
    let full = || Err(io::Error::new(io::ErrorKind::StorageFull, REASON));
    let (writer, thread) = writer(full);
    writer.write(vec![0]).await.unwrap();
    let errors = [
        writer.stopped().await,
        writer.write(vec![0]).await.unwrap_err(),
        writer.complete().await.unwrap_err(),
        writer.publish().await.unwrap_err(),
    ];
    for error in errors {
        assert_eq!(error.kind(), io::ErrorKind::StorageFull);
        assert_eq!(error.to_string(), REASON);
    }
    thread.join().unwrap();
}
