use super::join_test_support::{Control, chain};
use crate::reasoning::{Limit, ReasoningError, TripleCursor, TripleSource, joins::JoinCursor};
use std::{
    io,
    num::NonZeroU64,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

#[derive(Default)]
struct Counts {
    opens: AtomicUsize,
    live: AtomicUsize,
    peak: AtomicUsize,
    reads: AtomicUsize,
}
#[derive(Clone, Copy)]
enum Fault {
    None,
    Open,
    Eof,
    CancelEof,
}
struct Source {
    size: u64,
    counts: Arc<Counts>,
    fault: Fault,
    cancel: Arc<AtomicBool>,
}
struct Cursor {
    next: u64,
    end: u64,
    predicate: u64,
    counts: Arc<Counts>,
    fault: Fault,
    cancel: Arc<AtomicBool>,
}
impl Source {
    fn new(size: u64, fault: Fault, control: &Control) -> Self {
        assert!(size <= 1_000_000_000);
        Self {
            size,
            counts: Arc::new(Counts::default()),
            fault,
            cancel: control.0.clone(),
        }
    }
}
impl TripleSource for Source {
    type Term = u64;
    type Error = io::Error;
    type Cursor = Cursor;
    async fn scan(&self, pattern: [Option<u64>; 3]) -> io::Result<Cursor> {
        let predicate = pattern[1].expect("chain probes bind their predicate");
        assert!((10..=13).contains(&predicate));
        if predicate == 12 && matches!(self.fault, Fault::Open) {
            return Err(io::Error::other("opening a nested indexed probe failed"));
        }
        let mut next = pattern[0].unwrap_or(1);
        let mut end = pattern[0].unwrap_or(self.size).min(self.size);
        if let Some(object) = pattern[2] {
            let candidate = object.saturating_sub(1);
            next = next.max(candidate);
            end = end.min(candidate);
        }
        self.counts.opens.fetch_add(1, Ordering::Relaxed);
        let live = self.counts.live.fetch_add(1, Ordering::Relaxed) + 1;
        self.counts.peak.fetch_max(live, Ordering::Relaxed);
        Ok(Cursor {
            next,
            end,
            predicate,
            counts: self.counts.clone(),
            fault: self.fault,
            cancel: self.cancel.clone(),
        })
    }
}
impl TripleCursor for Cursor {
    type Term = u64;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[u64; 3]>> {
        self.counts.reads.fetch_add(1, Ordering::Relaxed);
        if self.next > self.end {
            if self.predicate == 13 {
                match self.fault {
                    Fault::Eof => return Err(io::Error::other("late nested EOF failure")),
                    Fault::CancelEof => self.cancel.store(true, Ordering::Relaxed),
                    _ => {}
                }
            }
            return Ok(None);
        }
        let row = [self.next, self.predicate, self.next + 1];
        self.next += 1;
        Ok(Some(row))
    }
}
impl Drop for Cursor {
    fn drop(&mut self) {
        self.counts.live.fetch_sub(1, Ordering::Relaxed);
    }
}

#[tokio::test]
async fn four_way_join_reads_on_demand_and_retains_only_one_cursor_per_premise() {
    // This is a lazy logical relation, not a persisted large-dataset/RSS benchmark.
    for size in [10, 1_000_000_000] {
        let mut control = Control::new();
        let source = Source::new(size, Fault::None, &control);
        let patterns = chain();
        let mut rows = JoinCursor::new(&source, &patterns);
        let mut work = 0;
        assert_eq!(source.counts.opens.load(Ordering::Relaxed), 0);
        assert!(
            rows.next(&mut control, &mut work, NonZeroU64::new(100).unwrap())
                .await
                .unwrap()
        );
        assert_eq!(
            rows.bindings()[..5],
            [Some(1), Some(2), Some(3), Some(4), Some(5)]
        );
        assert_eq!(
            rows.premises::<4>(),
            [[1, 10, 2], [2, 11, 3], [3, 12, 4], [4, 13, 5]]
        );
        assert_eq!(work, 4);
        assert_eq!(source.counts.opens.load(Ordering::Relaxed), 4);
        assert_eq!(source.counts.reads.load(Ordering::Relaxed), 4);
        assert_eq!(source.counts.peak.load(Ordering::Relaxed), 4);
        drop(rows);
        assert_eq!(source.counts.live.load(Ordering::Relaxed), 0);
    }
}

#[tokio::test]
async fn late_eof_cancel_and_opening_failures_abort_and_drop_all_nested_cursors() {
    for fault in [Fault::Eof, Fault::CancelEof, Fault::Open] {
        let mut control = Control::new();
        let source = Source::new(10, fault, &control);
        let patterns = chain();
        let mut rows = JoinCursor::new(&source, &patterns);
        let mut work = 0;
        let limit = NonZeroU64::new(100).unwrap();
        if !matches!(fault, Fault::Open) {
            assert!(rows.next(&mut control, &mut work, limit).await.unwrap());
        }
        let error = rows.next(&mut control, &mut work, limit).await.unwrap_err();
        assert!(match fault {
            Fault::CancelEof => matches!(error, ReasoningError::Cancelled),
            _ => matches!(error, ReasoningError::Storage(_)),
        });
        drop(rows);
        assert_eq!(source.counts.live.load(Ordering::Relaxed), 0);
    }
}

#[tokio::test]
async fn a_late_work_limit_does_not_become_successful_exhaustion() {
    let mut control = Control::new();
    let source = Source::new(10, Fault::None, &control);
    let patterns = chain();
    let mut rows = JoinCursor::new(&source, &patterns);
    let mut work = 0;
    let limit = NonZeroU64::new(4).unwrap();
    assert!(rows.next(&mut control, &mut work, limit).await.unwrap());
    assert!(matches!(
        rows.next(&mut control, &mut work, limit).await,
        Err(ReasoningError::LimitExceeded(Limit::Matches))
    ));
    assert_eq!(work, 4);
    drop(rows);
    assert_eq!(source.counts.live.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn empty_sources_finish_once_and_entry_cancellation_opens_nothing() {
    for cancelled in [false, true] {
        let mut control = Control::new();
        control.0.store(cancelled, Ordering::Relaxed);
        let source = Source::new(0, Fault::None, &control);
        let patterns = chain();
        let mut rows = JoinCursor::new(&source, &patterns);
        let mut work = 0;
        let limit = NonZeroU64::new(1).unwrap();
        let result = rows.next(&mut control, &mut work, limit).await;
        if cancelled {
            assert!(matches!(result, Err(ReasoningError::Cancelled)));
        } else {
            assert!(!result.unwrap());
            assert!(!rows.next(&mut control, &mut work, limit).await.unwrap());
        }
        assert_eq!(work, 0);
        assert_eq!(
            source.counts.opens.load(Ordering::Relaxed),
            usize::from(!cancelled)
        );
        assert_eq!(source.counts.live.load(Ordering::Relaxed), 0);
    }
}
