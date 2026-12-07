//! Complete-search acceptance starts with the explicit budget contract.
use super::{IdentityModel, IsomorphismFinder, IsomorphismLimits};
use std::num::{NonZeroU32, NonZeroU64};
#[test]
fn finder_requires_explicit_identity_and_bounded_work() {
    let finder = IsomorphismFinder::new(
        IdentityModel::Rdf12,
        IsomorphismLimits::new(
            NonZeroU64::new(100).unwrap(),
            NonZeroU64::new(1000).unwrap(),
            NonZeroU32::new(8).unwrap(),
        ),
    );
    assert_eq!(finder.identity_model(), IdentityModel::Rdf12);
}
