//! A query that becomes rules, and the same query in the store, have to give the same facts.
use crate::engine::{Collected, Engine, FindingKind, RuleSet, RunEnd};
use std::num::NonZeroU64;

#[path = "../../tests/shacl_rules_reference/cases.rs"]
mod cases;
#[path = "../../tests/engine_support/statements.rs"]
mod statements;
use cases::{Case, Extra, Rule, alike, line};
use statements::{Batches, Choice, Reader};

/// More than any case has that comes to an end.
const MOST: NonZeroU64 = NonZeroU64::new(3000).unwrap();

impl Case {
    /// The facts that the rules infer. `None` if there is no end.
    async fn inferred(&self, sets: &[&str], evaluates_all: bool) -> Option<Vec<String>> {
        let mut shapes = self.shapes();
        shapes.evaluates_all = evaluates_all;
        let sets = sets.iter().map(|name| name.parse::<RuleSet>().unwrap());
        let engine = Engine::new().rule_sets(sets).max_inferred(MOST);
        let quads = Reader::new().quads(&self.text());
        let mut results = Collected::default();
        let run = engine.shapes(shapes);
        let end = run.run(Batches::new(&quads, 100), &mut results).await;
        let end = end.unwrap_or_else(|error| panic!("{error}\n{self:#?}"));
        let mut findings = results.findings.iter();
        let refused = findings.find(|finding| finding.kind == FindingKind::UnusedRules);
        assert!(refused.is_none(), "{refused:#?}\n{self:#?}");
        matches!(end, RunEnd::Complete(_)).then(|| alike(results.facts.iter().map(line)))
    }
}
async fn compare(sets: &[&str], extra: Extra, count: u64) {
    let (mut useful, mut endless) = (0, 0);
    for number in 0..count {
        let case = Case::new(number, extra);
        let t = std::time::Instant::now();
        let translated = case.inferred(sets, false).await;
        let t1 = t.elapsed();
        let evaluated = case.inferred(sets, true).await;
        println!(
            "{number} {t1:?} {:?} {:?}",
            t.elapsed(),
            translated.as_ref().map(Vec::len)
        );
        assert_eq!(evaluated, translated, "case {number}: {case:#?}");
        let Some(facts) = translated else {
            endless += 1;
            continue;
        };
        useful += u64::from(!facts.is_empty() && case.rules.iter().any(Rule::has_order));
    }
    println!("{useful} cases with steps and facts, {endless} without an end");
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
    compare(&[], Extra::Values, 600).await;
}
