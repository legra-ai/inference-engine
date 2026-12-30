//! Patterns that take every triple give the same circles as one edge for each template.
use super::growth::Growth;
use crate::sparql_rl::{ParseOptions, RuleLimits, RuleSet};
use std::fmt::Write;

fn circles(rules: &str) -> Vec<Vec<usize>> {
    let limits = RuleLimits::standard();
    let text = format!("PREFIX : <http://example.org/>\n{rules}");
    let set = RuleSet::parse(&text, &ParseOptions::default(), &limits);
    let set = set.unwrap_or_else(|error| panic!("{error}\n{text}"));
    Growth::circles(&set.rules, &|class| vec![class.clone()], &limits)
}

struct Choice(u64);
impl Choice {
    fn of<'a>(&mut self, choices: &[&'a str]) -> &'a str {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let place = (mixed ^ (mixed >> 31)) % choices.len() as u64;
        choices[usize::try_from(place).unwrap()]
    }
}

#[test]
fn a_pattern_for_all_is_the_same_as_one_for_each() {
    let properties = [":p", ":q", ":r"];
    let (mut some, mut none) = (0, 0);
    for seed in 0..2_000 {
        let mut choice = Choice(seed);
        let (mut rules, mut slow) = (String::new(), String::new());
        for _ in 0..4 {
            let head = choice.of(&[":p", ":q", ":r", "?p"]);
            let object = choice.of(&["?new", "?y", ":c", "?x"]);
            let first = match head {
                "?p" => "?p",
                _ => choice.of(&["?p", ":p", ":q", ":r"]),
            };
            let second = choice.of(&properties);
            let set = choice.of(&["?z + 1", "?y + 1", "?z"]);
            let body = format!("?x {first} ?y . ?y {second} ?z .");
            let head = format!("RULE {{ ?x {head} {object} }} WHERE {{ {body}");
            // This filter never says more, but each template is looked at for it.
            let filter = "FILTER (?x != 0 && ?y != 0 && ?z != 0)";
            writeln!(rules, "{head} SET (?new := {set}) }}").unwrap();
            writeln!(slow, "{head} {filter} SET (?new := {set}) }}").unwrap();
        }
        let found = circles(&rules);
        assert_eq!(found, circles(&slow), "{rules}");
        *(if found.is_empty() {
            &mut none
        } else {
            &mut some
        }) += 1;
    }
    assert!(
        some > 200 && none > 200,
        "{some} with a circle, {none} without"
    );
}
#[test]
fn many_rules_can_read_all_properties() {
    let mut rules = String::new();
    for n in 0..3_000 {
        writeln!(
            rules,
            "RULE {{ ?x :p{n} ?z }} WHERE {{ ?x ?p ?y SET (?z := ?y + 1) }}"
        )
        .unwrap();
    }
    assert_eq!(circles(&rules), [Vec::from_iter(0..3_000)]);
}
#[test]
fn a_filter_can_leave_a_property_out() {
    let rule = |filter: &str| {
        circles(&format!(
            "RULE {{ ?x :p ?z }} WHERE {{ ?x ?p ?y {filter} SET (?z := ?y + 1) }}"
        ))
    };
    assert_eq!(rule(""), [[0]]);
    assert_eq!(rule("FILTER (?p != :q)"), [[0]]);
    assert!(rule("FILTER (?p != :p)").is_empty());
}
