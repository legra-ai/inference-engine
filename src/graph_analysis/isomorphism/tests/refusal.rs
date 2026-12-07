//! Incomplete attempts never supply false or successful partial certificates.
use super::super::{IdentityModel, IsomorphismError, IsomorphismFinder, IsomorphismLimits};
use super::{Scratch, bridge, finder, pair};
use std::num::{NonZeroU32, NonZeroU64};
#[tokio::test]
async fn eof_errors_cancellation_and_identity_failures_refuse_booleans() {
    let (left, right) = pair(vec![(None, vec![[0, 2, 3]])], vec![(None, vec![[5, 4, 2]])]);
    let mut broken = left.clone();
    broken.fail_eof = true;
    let mut scratch = Scratch::default();
    assert!(matches!(
        finder()
            .dataset_isomorphic(&broken, &right, &bridge(&broken, &right), &mut scratch)
            .await,
        Err(IsomorphismError::Source(_))
    ));
    assert!(scratch.finalized);
    let mut cancelled = right.clone();
    cancelled.cancel_eof = true;
    let mut scratch = Scratch::default();
    assert!(matches!(
        finder()
            .dataset_isomorphic(&left, &cancelled, &bridge(&left, &cancelled), &mut scratch)
            .await,
        Err(IsomorphismError::Cancelled)
    ));
    assert!(scratch.finalized);
    let (left, right) = pair(vec![(None, vec![[0, 2, 3]])], vec![(None, vec![[5, 4, 2]])]);
    let mut b = bridge(&left, &right);
    b.fail = true;
    let mut scratch = Scratch::default();
    assert!(matches!(
        finder()
            .dataset_isomorphic(&left, &right, &b, &mut scratch)
            .await,
        Err(IsomorphismError::Identity(_))
    ));
    assert!(scratch.finalized);
}
#[tokio::test]
async fn byte_and_step_refusals_finalize_and_cleanup_retains_prior_failure() {
    let (left, right) = pair(vec![(None, vec![[0, 2, 3]])], vec![(None, vec![[5, 4, 2]])]);
    let limits = |steps, bytes| {
        IsomorphismLimits::new(
            NonZeroU64::new(steps).unwrap(),
            NonZeroU64::new(bytes).unwrap(),
            NonZeroU32::new(8).unwrap(),
        )
    };
    let mut scratch = Scratch::default();
    assert!(matches!(
        IsomorphismFinder::new(IdentityModel::Rdf12, limits(1, 100))
            .dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut scratch)
            .await,
        Err(IsomorphismError::StepLimit)
    ));
    assert!(!scratch.begun && !scratch.finalized);
    let mut scratch = Scratch::default();
    assert!(matches!(
        IsomorphismFinder::new(IdentityModel::Rdf12, limits(2, 100))
            .dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut scratch)
            .await,
        Err(IsomorphismError::StepLimit)
    ));
    assert!(scratch.finalized);
    let mut scratch = Scratch {
        fail_finalize: true,
        ..Scratch::default()
    };
    assert!(matches!(
        IsomorphismFinder::new(IdentityModel::Rdf12, limits(2, 100))
            .dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut scratch)
            .await,
        Err(IsomorphismError::Cleanup { prior: Some(_), .. })
    ));
    let mut b = bridge(&left, &right);
    b.overcharge = true;
    let mut scratch = Scratch::default();
    assert!(matches!(
        finder()
            .dataset_isomorphic(&left, &right, &b, &mut scratch)
            .await,
        Err(IsomorphismError::IdentityByteLimit)
    ));
    assert!(scratch.finalized);
    let mut scratch = Scratch::default();
    assert!(matches!(
        IsomorphismFinder::new(IdentityModel::Rdf12, limits(100000, 1))
            .dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut scratch)
            .await,
        Err(IsomorphismError::Identity(_))
    ));
    assert!(scratch.finalized);
}
#[tokio::test]
async fn scratch_errors_and_unsupported_revision_do_not_become_negative_answers() {
    let (left, right) = pair(vec![(None, vec![[0, 2, 3]])], vec![(None, vec![[5, 4, 2]])]);
    let mut scratch = Scratch {
        fail_bind: true,
        ..Scratch::default()
    };
    assert!(matches!(
        finder()
            .dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut scratch)
            .await,
        Err(IsomorphismError::Scratch(_))
    ));
    assert!(scratch.finalized);
    let (left, right) = pair(vec![(None, vec![[1, 2, 6]])], vec![(None, vec![[1, 4, 6]])]);
    let f = IsomorphismFinder::new(
        IdentityModel::Rdf11,
        IsomorphismLimits::new(
            NonZeroU64::new(1000).unwrap(),
            NonZeroU64::new(1000).unwrap(),
            NonZeroU32::new(8).unwrap(),
        ),
    );
    let mut scratch = Scratch::default();
    assert!(matches!(
        f.dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut scratch)
            .await,
        Err(IsomorphismError::UnsupportedModel)
    ));
    assert!(scratch.finalized);
}
