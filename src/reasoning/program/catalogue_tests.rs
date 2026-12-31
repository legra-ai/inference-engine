//! The rules of the shared catalogue need no check and no order.
use super::RuleProgram;
use crate::reasoning::{ExecutionProfile, RuleSelection};
use datalog_structural_model::{Program, Rule};
use rdf_reasoning::{OwlCardinalityRuleId, OwlContradictionRuleId, OwlListRuleId, RuleId};
use std::num::NonZeroUsize;

fn assert_free(rules: Vec<Rule>) {
    let strata = rules.len().min(1);
    let program = Program { rules };
    program.validate().unwrap();
    let order = program.stratify().unwrap();
    assert_eq!(order.strata.len(), strata);
    assert_eq!(
        RuleProgram::order(&program).unwrap(),
        (order.rule_stratum, strata)
    );
}
#[test]
fn all_rules_of_the_catalogue_are_valid_and_wait_for_none() {
    assert_free(Vec::new());
    let selection = RuleSelection::owl2_rl();
    assert_free(selection.rules().map(RuleId::definition).collect());
    for rule in selection.checks() {
        assert_free(vec![OwlContradictionRuleId::definition(rule)]);
    }
    for rule in selection.cardinality_rules() {
        assert_free(vec![OwlCardinalityRuleId::definition(rule)]);
    }
    for clause in selection.list_rules() {
        for length in [1, 2, 5] {
            let rules = OwlListRuleId::rules(clause, NonZeroUsize::new(length).unwrap());
            assert_free(rules.unwrap().take(1).collect());
        }
    }
}
/// The closure can use the one for the other.
#[test]
fn the_rules_of_rdfs_have_the_same_order_as_a_profile_and_as_a_selection() {
    let profile = ExecutionProfile::RdfsCore;
    let (one, other) = (profile.into(), RuleProgram::from(&profile.selection()));
    let one: RuleProgram = one;
    assert_eq!(format!("{one:?}"), format!("{other:?}"));
}
