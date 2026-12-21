//! Measurements that chose the join method for cyclic rules: the binary sorted
//! joins of this store, against a worst-case optimal join that intersects sorted
//! lists one variable at a time. Run with
//! `cargo test --release cyclic -- --ignored --nocapture`.
use super::tests::{atom, close, env, rule};
use std::{collections::BTreeSet, time::Instant};

/// Edges of property 1: `m` of them between `n` nodes, or with a few hubs.
fn edges(n: u64, m: u64, skewed: bool) -> Vec<[u64; 3]> {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = |limit: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % limit
    };
    let node = |next: &mut dyn FnMut(u64) -> u64| {
        if skewed && next(4) == 0 {
            10 + next(8)
        } else {
            10 + next(n)
        }
    };
    let rows: BTreeSet<_> = (0..m)
        .map(|_| [node(&mut next), 1, node(&mut next)])
        .filter(|[s, _, o]| s != o)
        .collect();
    rows.into_iter().collect()
}

/// Triangles `x → y → z → x`, by binary joins: each pair of edges, then a lookup of
/// the third. Returns the triangles and the pairs that were made.
fn binary(edges: &[[u64; 3]]) -> (u64, u64) {
    let all: BTreeSet<_> = edges.iter().map(|[s, _, o]| (*s, *o)).collect();
    let (mut pairs, mut found) = (0, 0);
    for &(x, y) in &all {
        for &(_, z) in all.range((y, 0)..(y + 1, 0)) {
            pairs += 1;
            found += u64::from(all.contains(&(z, x)));
        }
    }
    (found, pairs)
}
/// The same, one variable at a time: `z` is in the intersection of the successors
/// of `y` and the predecessors of `x`.
fn intersecting(edges: &[[u64; 3]]) -> (u64, u64) {
    let forward: BTreeSet<_> = edges.iter().map(|[s, _, o]| (*s, *o)).collect();
    let backward: BTreeSet<_> = edges.iter().map(|[s, _, o]| (*o, *s)).collect();
    let (mut steps, mut found) = (0, 0);
    for &(x, y) in &forward {
        let mut after = forward
            .range((y, 0)..(y + 1, 0))
            .map(|(_, z)| *z)
            .peekable();
        let mut before = backward
            .range((x, 0)..(x + 1, 0))
            .map(|(_, z)| *z)
            .peekable();
        while let (Some(a), Some(b)) = (after.peek(), before.peek()) {
            steps += 1;
            match a.cmp(b) {
                std::cmp::Ordering::Less => drop(after.next()),
                std::cmp::Ordering::Greater => drop(before.next()),
                std::cmp::Ordering::Equal => {
                    found += 1;
                    after.next();
                    before.next();
                }
            }
        }
    }
    (found, steps)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn cyclic_join_methods() {
    let triangle = rule(
        atom(0, 2, 2),
        vec![atom(0, 1, 1), atom(1, 1, 2), atom(2, 1, 0)],
    );
    for (name, skewed) in [("uniform", false), ("skewed", true)] {
        for (n, m) in [(100_000, 400_000), (20_000, 400_000)] {
            let edges = edges(n, m, skewed);
            let started = Instant::now();
            let (found, pairs) = binary(&edges);
            let binary_time = started.elapsed().as_secs_f64();
            let started = Instant::now();
            let (same, steps) = intersecting(&edges);
            let intersect_time = started.elapsed().as_secs_f64();
            assert_eq!(found, same);
            let env = env(1, None);
            let started = Instant::now();
            let (relation, _) = close(&env, &edges, std::slice::from_ref(&triangle)).await;
            let store_time = started.elapsed().as_secs_f64();
            println!(
                "{name} {n} nodes {} edges: {found} triangles; binary {pairs} pairs {binary_time:.2} s; \
                 intersecting {steps} steps {intersect_time:.2} s; store, one worker, {} rows {store_time:.2} s",
                edges.len(),
                relation.rows(),
            );
        }
    }
}
