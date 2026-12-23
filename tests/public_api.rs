//! Public profile compilation and unsupported-selection regressions.
use inference_engine::{DEFAULT_RULE_SETS, compile_profile, rule_sets};
use rdf_reasoning::Exclusion;

#[test]
fn compiles_checked_shared_rules_without_claiming_execution() {
    let profile = compile_profile("rdfs-core").unwrap();
    assert_eq!(profile.program.rules.len(), 14);
    profile.program.validate().unwrap();
    assert!(!profile.exclusions.is_empty());
}

#[test]
fn unsupported_full_profile_fails_instead_of_downgrading() {
    assert!(compile_profile("owl-horst").is_err());
}

/// The program says what it leaves to an executor.
#[test]
fn owl2_rl_compiles_with_its_obligations() {
    let profile = compile_profile("owl2-rl").unwrap();
    profile.program.validate().unwrap();
    for exclusion in [Exclusion::ListRules, Exclusion::DatatypeSemantics] {
        assert!(profile.exclusions.contains(&exclusion), "{exclusion:?}");
    }
}

/// The default is the whole of OWL 2 RL, and has a name.
#[test]
fn rule_sets_have_the_name_of_the_standard() {
    let names: Vec<_> = rule_sets().collect();
    assert!(names.contains(&"owl2-rl"));
    assert!(DEFAULT_RULE_SETS.iter().all(|name| names.contains(name)));
    assert!(!DEFAULT_RULE_SETS.contains(&"owl2-rl"));
}
