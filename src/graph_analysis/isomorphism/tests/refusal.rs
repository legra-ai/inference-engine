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

#[tokio::test]
async fn every_scratch_operation_error_poisoning_still_finalizes() {
    let (left, right) = pair(
        vec![(None, vec![[0, 2, 3], [1, 2, 4]])],
        vec![(None, vec![[1, 4, 0], [5, 4, 2]])],
    );
    let mut successful = Scratch::default();
    assert!(
        finder()
            .dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut successful)
            .await
            .unwrap()
    );
    assert!(successful.operations > 20);
    for fail_at in 1..=successful.operations {
        let mut scratch = Scratch {
            fail_at: Some(fail_at),
            ..Scratch::default()
        };
        assert!(
            matches!(
                finder()
                    .dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut scratch)
                    .await,
                Err(IsomorphismError::Scratch(_))
            ),
            "operation {fail_at}"
        );
        assert!(scratch.poisoned);
        assert_eq!(scratch.finalized, scratch.begun);
    }
}

#[tokio::test]
async fn candidate_match_does_not_hide_verification_or_final_catalog_eof() {
    for fail_at in 3..=5 {
        let (left, mut right) = pair(vec![(None, vec![[0, 2, 3]])], vec![(None, vec![[5, 4, 2]])]);
        right.fail_eof_at = Some(fail_at);
        let mut scratch = Scratch::default();
        assert!(
            matches!(
                finder()
                    .dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut scratch)
                    .await,
                Err(IsomorphismError::Target(_))
            ),
            "EOF {fail_at}"
        );
        assert!(scratch.finalized);
        let (left, mut right) = pair(vec![(None, vec![[0, 2, 3]])], vec![(None, vec![[5, 4, 2]])]);
        right.cancel_eof_at = Some(fail_at);
        let mut scratch = Scratch::default();
        assert!(
            matches!(
                finder()
                    .dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut scratch)
                    .await,
                Err(IsomorphismError::Cancelled)
            ),
            "EOF {fail_at}"
        );
        assert!(scratch.finalized);
    }
}

#[tokio::test]
async fn malformed_candidate_position_cannot_prove_non_isomorphism() {
    let (left, right) = pair(vec![(None, vec![[0, 2, 3]])], vec![(None, vec![[5, 4, 2]])]);
    let mut scratch = Scratch {
        corrupt_frame: true,
        ..Scratch::default()
    };
    assert!(matches!(
        finder()
            .dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut scratch)
            .await,
        Err(IsomorphismError::ProviderInvariant)
    ));
    assert!(scratch.finalized);
}

#[tokio::test]
async fn cleanup_exposes_original_failure_and_suppresses_success() {
    let (left, right) = pair(vec![(None, vec![[0, 2, 3]])], vec![(None, vec![[5, 4, 2]])]);
    let mut scratch = Scratch {
        fail_finalize: true,
        ..Scratch::default()
    };
    let error = finder()
        .dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut scratch)
        .await
        .unwrap_err();
    assert!(matches!(
        &error,
        IsomorphismError::Cleanup { prior: None, .. }
    ));
    assert!(std::error::Error::source(&error).is_some());
    let mut scratch = Scratch {
        fail_finalize: true,
        fail_bind: true,
        ..Scratch::default()
    };
    let error = finder()
        .dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut scratch)
        .await
        .unwrap_err();
    assert!(matches!(
        &error,
        IsomorphismError::Cleanup { prior: Some(_), .. }
    ));
    assert!(
        std::error::Error::source(&error)
            .unwrap()
            .to_string()
            .contains("scratch")
    );
}

#[tokio::test]
async fn configured_term_edge_depth_is_checked_at_its_exact_boundary() {
    let (mut left, mut right) = pair(vec![(None, vec![[1, 2, 7]])], vec![(None, vec![[1, 4, 7]])]);
    let mut nodes = (*left.nodes).clone();
    nodes.push(super::Node::Triple([0, 2, 6]));
    left.nodes = std::sync::Arc::new(nodes);
    let mut nodes = (*right.nodes).clone();
    nodes.push(super::Node::Triple([5, 4, 6]));
    right.nodes = std::sync::Arc::new(nodes);
    for depth in [1, 2] {
        let limits = IsomorphismLimits::new(
            NonZeroU64::new(100000).unwrap(),
            NonZeroU64::new(100000).unwrap(),
            NonZeroU32::new(depth).unwrap(),
        );
        let mut scratch = Scratch::default();
        let result = IsomorphismFinder::new(IdentityModel::Rdf12, limits)
            .dataset_isomorphic(&left, &right, &bridge(&left, &right), &mut scratch)
            .await;
        if depth == 1 {
            assert!(matches!(result, Err(IsomorphismError::TermDepth)))
        } else {
            assert!(result.unwrap())
        }
        assert!(scratch.finalized);
    }
}
