//! Checks rule provenance against the compiled reasoning dependency.

use inference_engine::reasoning::{ExecutionProfile, Reasoner, RunLimits};
use std::num::{NonZeroU32, NonZeroU64};

#[test]
fn runtime_identity_matches_the_compiled_rule_catalogue() {
    let reasoner = Reasoner::new(
        ExecutionProfile::RdfsCore,
        RunLimits::new(NonZeroU32::MIN, NonZeroU64::MIN, NonZeroU64::MIN),
    );
    assert_eq!(reasoner.rule_catalogue(), rdf_reasoning::RULE_CATALOGUE_ID);
}
