//! A query that becomes rules, and the same query in the store, have to give the same facts.
use crate::{
    engine::{Collected, Engine, FindingKind, RuleSet, RunEnd},
    shacl::ShapesGraph,
};
use std::num::NonZeroU64;

#[path = "../../../tests/shacl_rules_reference/cases.rs"]
mod cases;
mod evaluated;
#[path = "../../../tests/engine_support/statements.rs"]
mod statements;
use cases::{Case, Extra, Rule, alike, line};
use statements::{Batches, Choice, Reader};

/// Some rules count what they infer, for ever. Hardly any others get so far.
const MOST: NonZeroU64 = NonZeroU64::new(120).unwrap();

/// The facts that the rules infer. `None` if there are too many.
async fn inferred(
    data: &str,
    shapes: ShapesGraph,
    sets: &[&str],
    memory: Option<u64>,
) -> Option<Vec<String>> {
    let sets = sets.iter().map(|name| name.parse::<RuleSet>().unwrap());
    let engine = Engine::new().rule_sets(sets).max_inferred(MOST);
    let engine = match memory {
        Some(memory) => engine.memory(memory),
        None => engine,
    };
    let quads = Reader::new().quads(data);
    let mut results = Collected::default();
    let run = engine.shapes(shapes);
    let end = run.run(Batches::new(&quads, 100), &mut results).await;
    let end = end.unwrap_or_else(|error| panic!("{error}\n{data}"));
    let mut findings = results.findings.iter();
    let refused = findings.find(|finding| finding.kind == FindingKind::UnusedRules);
    assert!(refused.is_none(), "{refused:#?}\n{data}");
    matches!(end, RunEnd::Complete(_)).then(|| alike(results.facts.iter().map(line)))
}
async fn compare(sets: &[&str], extra: Extra, count: u64) {
    let (mut useful, mut endless) = (0, 0);
    for number in 0..count {
        let case = Case::new(number, extra);
        let counts_all = |rule: &Rule| rule.query.contains("(COUNT(DISTINCT *)");
        if extra == Extra::Paths && case.rules.iter().any(counts_all) {
            // The store does not count the node between two steps of a path yet, as rules do.
            continue;
        }
        let translated = inferred(&case.text(), case.shapes(), sets, None).await;
        let mut shapes = case.shapes();
        shapes.evaluates_all = true;
        // Some with so little memory that rows go to disk.
        let memory = (number % 5 == 0).then_some(1 << 20);
        let evaluated = inferred(&case.text(), shapes, sets, memory).await;
        assert_eq!(evaluated, translated, "case {number}: {case:#?}");
        let Some(facts) = translated else {
            endless += 1;
            continue;
        };
        useful += u64::from(!facts.is_empty() && case.rules.iter().any(Rule::has_order));
    }
    println!("{useful} cases with steps and facts, {endless} with too many");
    assert!(useful > count / 2, "most cases have to show something");
}
#[tokio::test]
async fn both_ways_infer_the_same() {
    compare(&[], Extra::Nothing, 300).await;
}
#[tokio::test]
async fn both_ways_see_what_is_entailed() {
    compare(&["rdfs-core"], Extra::Nothing, 150).await;
}
#[tokio::test]
async fn both_ways_have_the_same_focus_nodes() {
    compare(&[], Extra::Conditions, 300).await;
}
#[tokio::test]
async fn both_ways_follow_paths() {
    compare(&[], Extra::Paths, 200).await;
}
#[tokio::test]
async fn both_ways_run_beside_queries_that_have_only_one() {
    compare(&[], Extra::Solutions, 300).await;
}
#[tokio::test]
async fn both_ways_go_on_without_a_value() {
    compare(&[], Extra::Values, 400).await;
}
