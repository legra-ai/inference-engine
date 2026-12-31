//! What happens to sorted rows when the disk, or the caller, gives up.
use super::{
    Budget, Env, View,
    budget::MemoryExhausted,
    derive::{Derivation, Reading, Reservations, chain},
    disk::Disk,
    key::Key,
    limits::Limits,
    relation::Relation,
    run::{Keys, Run},
    texts::{TextReader, Texts},
};
use crate::engine::ScratchFiles;
use crate::engine::id::{Id, TermClass};
use std::{io, num::NonZeroUsize, sync::Arc, time::Duration};

/// So little memory that every row goes to disk. In a container, the memory of the process would
/// count too, and that has all the other tests in it.
fn tight() -> Env {
    let limits = Limits {
        enforced: false,
        ..Limits::detect()
    };
    let budget = Budget::within(limits, Some(1 << 20), NonZeroUsize::new(2));
    let disk = Disk::new(ScratchFiles::System, u64::MAX, &budget).unwrap();
    Env::new(budget, disk, u64::MAX)
}
/// Distinct rows that compress badly, in no order.
fn rows(count: u64) -> Vec<Key> {
    const MASK: u64 = (1 << 40) - 1;
    let mixed = |n: u64| n.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 24;
    (0..count)
        .map(|n| Key::pack([mixed(n) & MASK, mixed(n + count) & MASK, n]))
        .collect()
}
async fn sort(env: &Arc<Env>, rows: &[Key]) -> io::Result<Keys> {
    let mut session = env.sort();
    for part in rows.chunks(1000) {
        session.extend(part).await?;
    }
    Ok(session.finish().await?)
}
async fn read(keys: &Keys) -> Vec<Key> {
    let mut all = Vec::new();
    let mut cursor = keys.cursor();
    while let Some(rows) = cursor.next().await.unwrap() {
        all.extend_from_slice(rows);
    }
    all
}

#[tokio::test]
async fn a_full_disk_leaves_the_rows_in_memory() {
    let env = Arc::new(tight());
    let mut expected = rows(200_000);
    let before = sort(&env, &expected[..100_000]).await.unwrap();
    assert!(env.disk.used() > 0 && !before.is_in_memory());
    env.disk.break_down(io::ErrorKind::StorageFull);
    let after = sort(&env, &expected[100_000..]).await.unwrap();
    assert!(after.is_in_memory() && !env.disk.is_usable());
    let mut found = read(&before).await;
    found.extend(read(&after).await);
    found.sort_unstable();
    expected.sort_unstable();
    assert!(found == expected);
    drop((before, after));
    assert_eq!(env.budget.held(), 0);
}

#[tokio::test]
async fn any_other_write_error_ends_the_sort_and_returns_the_space() {
    let env = Arc::new(tight());
    env.disk.break_down(io::ErrorKind::PermissionDenied);
    let error = sort(&env, &rows(100_000)).await.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!((env.disk.used(), env.budget.held()), (0, 0));
}

#[tokio::test]
async fn without_a_disk_the_error_comes_before_memory_runs_out() {
    let mut env = tight();
    Arc::get_mut(&mut env.disk).unwrap().remove();
    let env = Arc::new(env);
    let little = sort(&env, &rows(100_000)).await.unwrap();
    assert!(little.is_in_memory());
    let error = sort(&env, &rows(3_000_000)).await.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::OutOfMemory);
    assert!(error.get_ref().unwrap().is::<MemoryExhausted>());
    drop(little);
    assert_eq!(env.budget.held(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_abandoned_round_ends_its_tasks_and_returns_its_space() {
    let env = Arc::new(tight());
    let (rows, rules) = chain(20_000);
    for wait in [0, 1, 5, 20, 100] {
        let mut relation = Relation::default();
        let keys = sort(&env, &rows).await.unwrap();
        relation.push(&env, keys).await.unwrap();
        let view: View = relation.view();
        let nothing = Reservations {
            hidden: Arc::new([]),
            review: None,
            reports: false,
            counts: true,
        };
        let mut round = Derivation::start(&env, Reading::of(&rules, &view, None), nothing)
            .await
            .unwrap();
        let result = tokio::time::timeout(Duration::from_millis(wait), round.next()).await;
        drop((result, round, view, relation));
        let ended = async {
            // A write that has begun keeps its file until it is done.
            while Arc::strong_count(&env) > 1 || env.disk.used() > 0 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        let ended = tokio::time::timeout(Duration::from_secs(10), ended).await;
        ended.expect("a task, a run or a file is left over");
        assert_eq!(env.budget.held(), 0);
    }
}

#[tokio::test]
async fn long_texts_are_read_together_only_up_to_a_limit() {
    let env = Arc::new(tight());
    let texts = Arc::new(Texts::new(&env));
    let text = |n: u64| format!("{n:05}-").repeat(1000);
    for n in 1..=1000 {
        texts.append(&text(n));
        texts.seal().await.unwrap();
    }
    assert!(texts.is_spilled());
    let ids: Vec<_> = (1..=1000)
        .map(|n| Id::new(n, TermClass::Iri).unwrap())
        .collect();
    let fetched = Arc::new(texts.fetch(&ids).await.unwrap());
    let most = env.budget.text_bytes();
    assert!((most / 2..=most).contains(&fetched.bytes()));
    // The others are read one by one.
    let mut reader = TextReader::new(&texts);
    reader.expect(&fetched);
    for id in ids {
        assert_eq!(reader.get(id).await.unwrap(), text(id.ordinal()));
    }
}

/// Every round of a run keeps a view of the round before it.
#[tokio::test]
async fn many_small_rounds_leave_few_runs_and_views_stay_what_they_were() {
    const ROUNDS: usize = 500;
    let count = |runs: Vec<Arc<Run>>| runs.iter().map(|run| run.keys.rows()).sum::<u64>();
    let env = Arc::new(tight());
    let rows = rows(ROUNDS as u64);
    let mut relation = Relation::default();
    let mut views: Vec<View> = Vec::new();
    // One that lives as long as the run.
    let mut first = None;
    for (round, row) in rows.iter().enumerate() {
        let keys = sort(&env, &[*row]).await.unwrap();
        relation.push(&env, keys).await.unwrap();
        let view = relation.view();
        if round == 100 {
            first = Some(view.clone());
        }
        if let Some(earlier) = views.last() {
            // Exactly the row of this round is new.
            let [added] = &view.added(earlier)[..] else {
                panic!("round {round}: a merge crossed a view");
            };
            assert_eq!(read(&added.keys).await, [*row]);
            assert_eq!(count(view.before(earlier)), round as u64);
        }
        views.push(view);
        if views.len() > 2 {
            views.remove(0);
        }
        assert!(relation.runs().count() <= 40, "round {round}");
    }
    let (first, last) = (first.unwrap(), relation.view());
    assert_eq!(count(first.runs()), 101);
    assert_eq!(count(last.added(&first)), 399);
    assert_eq!(count(last.before(&first)), 101);
}
