//! Finite semantic acceptance and refusal fixtures; persistence is tested separately.
mod fixture;
mod refusal;
mod requirements;
mod scratch;
use super::{IdentityModel, IsomorphismFinder, IsomorphismLimits};
use fixture::{Left, Node, Right, Snapshot, bridge};
use scratch::Scratch;
use std::num::{NonZeroU32, NonZeroU64};
fn finder() -> IsomorphismFinder {
    IsomorphismFinder::new(
        IdentityModel::Rdf12,
        IsomorphismLimits::new(
            NonZeroU64::new(1_000_000).unwrap(),
            NonZeroU64::new(1_000_000).unwrap(),
            NonZeroU32::new(8).unwrap(),
        ),
    )
}
fn pair(
    mut left: Vec<(Option<u16>, Vec<[u16; 3]>)>,
    mut right: Vec<(Option<u16>, Vec<[u16; 3]>)>,
) -> (Snapshot<Left>, Snapshot<Right>) {
    if left.is_empty() {
        left.push((None, vec![]));
    }
    if right.is_empty() {
        right.push((None, vec![]));
    }
    (
        Snapshot::new(
            vec![
                Node::Blank,
                Node::Blank,
                Node::Fixed("iri:p"),
                Node::Fixed("literal:a^^urn:t"),
                Node::Fixed("literal:b^^urn:t"),
                Node::Fixed("iri:g"),
                Node::Triple([0, 2, 3]),
            ],
            left,
        ),
        Snapshot::new(
            vec![
                Node::Fixed("literal:b^^urn:t"),
                Node::Blank,
                Node::Fixed("literal:a^^urn:t"),
                Node::Fixed("iri:g"),
                Node::Fixed("iri:p"),
                Node::Blank,
                Node::Triple([5, 4, 2]),
            ],
            right,
        ),
    )
}
async fn compare(left: &Snapshot<Left>, right: &Snapshot<Right>) -> bool {
    let mut scratch = Scratch::default();
    let result = finder()
        .dataset_isomorphic(left, right, &bridge(left, right), &mut scratch)
        .await
        .unwrap();
    assert!(scratch.finalized);
    result
}
#[test]
fn finder_requires_explicit_identity_and_bounded_work() {
    assert_eq!(finder().identity_model(), IdentityModel::Rdf12);
}

fn run(future: impl std::future::Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future);
}
