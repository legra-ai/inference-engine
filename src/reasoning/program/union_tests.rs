//! Several programs in one.
use super::{Rule, RuleProgram};
use crate::sparql_rl::{ParseOptions, RuleLimits, RuleSet};

/// Programs with a `NOT`, a `GROUP`, facts, and constants that several of them have.
const PROGRAMS: [&str; 6] = [
    "RULE { ?x :b ?y } WHERE { ?x :a ?y }",
    "RULE { ?x :c ?y } WHERE { ?x :b ?y NOT { ?x :d ?y } }
     RULE { ?x :e ?y } WHERE { ?x :c ?y NOT { ?y :a ?x } }",
    "DATA { :i :a :j } RULE { ?x :n ?n } WHERE { GROUP BY ?x { ?x :b ?y } [ ?n := COUNT(*) ] }",
    "RULE { ?x :far ?y } WHERE { ?x :far ?z . ?z :a ?y }",
    "RULE { ?x :f ?y } WHERE { ?x :e ?y } RULE { ?x :g ?y } WHERE { ?x :f ?y NOT { ?x :b ?y } }",
    "RULE { ?x :b ?y } WHERE { ?x :a ?y }",
];

/// The numbers of what a run watches, in the order of the strata.
fn numbers(program: &RuleProgram) -> Vec<String> {
    let text = format!("{program:?}");
    let numbers = text.split("watched: Some(").skip(1);
    let numbers = numbers.map(|text| text.split(')').next().unwrap().to_owned());
    numbers.collect()
}
fn compiled(rules: &str) -> RuleProgram {
    let limits = RuleLimits::standard();
    let text = format!("PREFIX : <http://example.org/>\n{rules}");
    let rules = RuleSet::parse(&text, &ParseOptions::default(), &limits).unwrap();
    let program = rules.check(&limits).unwrap().executable(&limits).unwrap();
    RuleProgram::clone(program.program())
}

/// The order of rules and constants and every number are the same, so a run says the same.
#[test]
fn all_at_once_is_the_same_as_one_after_the_other() {
    let programs = PROGRAMS.map(compiled);
    for start in 0..PROGRAMS.len() {
        for own in [&RuleProgram::default(), &programs[start]] {
            // Also with each of them as the last one, and with programs that come twice.
            let others = || programs[start..].iter().chain(&programs);
            let one_by_one = others().fold(own.clone(), |all, program| all.extended_by([program]));
            let at_once = own.extended_by(others());
            assert_eq!(format!("{at_once:?}"), format!("{one_by_one:?}"), "{start}");
            let one_by_one = programs[..=start]
                .iter()
                .fold(own.clone(), |all, program| all.extended_by([program]));
            let at_once = own.extended_by(&programs[..=start]);
            assert_eq!(format!("{at_once:?}"), format!("{one_by_one:?}"), "{start}");
        }
    }
}
/// The rules that a `NOT` or `GROUP` can read have started before it, and the numbers of these
/// follow the strata.
#[test]
fn a_rule_that_can_become_wrong_starts_after_the_others() {
    let programs = PROGRAMS.map(compiled);
    let all = RuleProgram::default().extended_by(programs.iter().chain(&programs));
    let mut kinds = Vec::new();
    for stratum in &all.strata {
        let is_revocable = stratum.iter().any(Rule::is_revocable);
        let is_same = |rule: &Rule<usize>| rule.is_revocable() == is_revocable;
        assert!(stratum.iter().all(is_same), "{stratum:?}");
        kinds.push(is_revocable);
    }
    assert!(kinds.contains(&true) && kinds.contains(&false));
    let numbers = numbers(&all);
    let expected: Vec<_> = (0..numbers.len())
        .map(|number| number.to_string())
        .collect();
    assert_eq!(numbers, expected);
}
/// What a layer watches keeps the numbers that it has among all layers.
#[test]
fn numbers_of_a_layer_stay() {
    let layers =
        [1, 4].map(|place| RuleProgram::default().extended_by([&compiled(PROGRAMS[place])]));
    let (layers, _) = RuleProgram::numbered_together(layers.iter());
    assert_eq!(numbers(&layers[0]), ["0", "1"]);
    assert_eq!(numbers(&layers[1]), ["2"]);
    assert_eq!(
        numbers(&RuleProgram::default().extended_by([&layers[1]])),
        ["2"]
    );
    let after_one = compiled(PROGRAMS[4]).extended_by([&layers[1]]);
    assert_eq!(numbers(&after_one), ["0", "3"]);
}
