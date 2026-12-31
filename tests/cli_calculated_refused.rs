//! A join calculates a value before it reads the pattern that has it, also for a match that a
//! later pattern or filter drops. If the store refuses the value of such a match, because it is
//! too long, the run goes on. It ends only if the match is complete.
#![cfg(feature = "cli")]
mod sparql_rl_command_support;
use sparql_rl_command_support::{Scene, set};
use std::{collections::BTreeSet, fmt::Write};

/// The steps are far fewer than one for each pair of a long text and another text: the pattern
/// that drops these matches comes before the one that has nothing to do with them.
const LIMIT: [&str; 4] = ["--max-term-bytes", "1000", "--max-steps", "1000000"];
/// Each set of options has to find the same.
const OPTIONS: [&str; 3] = ["--workers 1", "--workers 8", "--workers 2 --max-memory 1"];
/// More than one group of matches.
const COUNT: usize = 3000;

/// `COUNT` things whose text, taken twice, another thing has, and as many whose text is then
/// too long. Only the first ones are `:ok`, and so are so many others that no join starts there.
/// It starts with the texts, and calculates before it knows which things are `:ok`.
fn data() -> String {
    let mut data = String::new();
    for n in 0..COUNT {
        writeln!(data, ":a{n} :p 'w{n} ' ; :ok {n} . :b{n} :q 'w{n} w{n} ' .").unwrap();
        writeln!(data, ":long{n} :p '{n:0600}' ; :bad 1 .").unwrap();
        writeln!(data, ":c{n} :ok 1 , 2 , 3 .").unwrap();
    }
    data
}
/// The pairs that a rule has to find.
fn pairs() -> BTreeSet<String> {
    (0..COUNT).map(|n| format!(":a{n} :r :b{n}")).collect()
}
fn scenes(data: &str, rules: &str) -> impl Iterator<Item = (Scene, Vec<&'static str>)> {
    let scenes = OPTIONS.map(|options| {
        let mut args = vec!["d.ttl", "--rules", "r.srl", "--emit", "inferred"];
        args.extend(options.split(' ').chain(LIMIT));
        (Scene::new(&[("d.ttl", data), ("r.srl", rules)]), args)
    });
    scenes.into_iter()
}
fn assert_facts(data: &str, rules: &str, expected: &BTreeSet<String>) {
    for (scene, args) in scenes(data, rules) {
        let mut found = scene.facts(&args);
        found.retain(|fact| fact.contains(" :r "));
        assert!(
            found == *expected,
            "{rules} {args:?}: {} facts",
            found.len()
        );
    }
}
#[test]
fn a_match_that_goes_does_not_end_the_run() {
    let data = data();
    for conditions in [
        // The filter is known before the value.
        "FILTER (STRLEN(?a) < 100) SET (?k := CONCAT(?a, ?a)) ?y :q ?k",
        "SET (?k := CONCAT(?a, ?a)) ?y :q ?k . FILTER (STRLEN(?a) < 100)",
        // A later pattern does not match.
        "SET (?k := CONCAT(?a, ?a)) ?y :q ?k . ?x :ok ?z",
        // The value is needed for another one.
        "SET (?k := CONCAT(?a, ?a)) SET (?l := CONCAT(?k, '')) ?y :q ?l . ?x :ok ?z",
        // The same value twice, and a test that two terms are the same.
        "SET (?k := CONCAT(?a, ?a)) ?y :q ?k . ?y2 :q ?k . FILTER (sameTerm(?y, ?y2)) ?x :ok ?z",
    ] {
        let rule = format!("RULE {{ ?x :r ?y }} WHERE {{ ?x :p ?a . {conditions} }}");
        assert_facts(&data, &rule, &pairs());
    }
}
/// The first matches have given facts and blank nodes when a value is refused. Each comes once.
#[test]
fn what_other_matches_give_comes_once() {
    let rule = "RULE { ?x :r [ :to ?y ] } WHERE
        { ?x :p ?a . SET (?k := CONCAT(?a, ?a)) ?y :q ?k . ?x :ok ?z }";
    let data = data();
    for (scene, args) in scenes(&data, rule) {
        let found = scene.facts(&args);
        assert_eq!(found.len(), 2 * COUNT, "{args:?}");
        let mut nodes = BTreeSet::new();
        for fact in found.iter().filter(|fact| fact.contains(" :r ")) {
            let (_, node) = fact.split_once(" :r ").unwrap();
            nodes.insert(node.to_owned());
        }
        assert_eq!(nodes.len(), COUNT, "{args:?}");
        for node in &nodes {
            assert!(node.starts_with("_:"), "{node}");
        }
    }
}
/// A value that a complete match needs still ends the run, and nothing is written.
#[test]
fn a_complete_match_ends_the_run() {
    let mut data = data();
    data.push_str(":long7 :ok 1 .");
    for rule in [
        // Whether a fact has the value is not asked first.
        "RULE { ?x :r ?y } WHERE { ?x :p ?a . SET (?k := CONCAT(?a, ?a)) ?y :q ?k . ?x :ok ?z }",
        "RULE { ?x :r ?k } WHERE { ?x :p ?a . SET (?k := CONCAT(?a, ?a)) SET (?l := SUBSTR(?k, 1, 9))
            ?y :q ?l . ?x :ok ?z }",
    ] {
        let mut data = data.clone();
        // The first nine letters of the long text.
        data.push_str(":start :q '000000000' .");
        for (scene, args) in scenes(&data, rule) {
            let refusal = scene.refusal(&args);
            assert!(refusal.contains("term byte limit exceeded"), "{refusal}");
        }
    }
}
/// The match is also kept for the round in which its facts are found, and for `NOT` and `GROUP`.
#[test]
fn facts_of_other_rounds() {
    let mut data = String::from(":n0 :start 1 .");
    for n in 0..40 {
        let text = if n % 2 == 0 { "w" } else { "" };
        let long = "l".repeat(600 * (n % 2));
        writeln!(data, ":n{n} :next :n{} ; :p '{text}{long}{n}' .", n + 1).unwrap();
        writeln!(data, ":b{n} :q 'w{n}w{n}' .").unwrap();
    }
    data.push_str(":n4 :bad 1 .");
    let reach = "RULE { ?x :reach ?x } WHERE { ?x :start 1 }
        RULE { ?x :reach ?z } WHERE { ?x :reach ?y . ?y :next ?z }";
    let even = |but: usize| (0..40).step_by(2).filter(move |n| *n != but);
    let rule =
        "RULE { ?x :r ?y } WHERE { :n0 :reach ?x . ?x :p ?a . SET (?k := CONCAT(?a, ?a)) ?y :q ?k .
        FILTER (STRSTARTS(?a, 'w')) NOT { ?x :bad 1 } }";
    let expected = even(4).map(|n| format!(":n{n} :r :b{n}")).collect();
    assert_facts(&data, &format!("{reach}\n{rule}"), &expected);
    let rule = "RULE { ?y :r ?n } WHERE { ?x :p ?a . SET (?k := CONCAT(?a, ?a)) ?y :q ?k .
        FILTER (STRSTARTS(?a, 'w')) GROUP BY ?y { ?y :q ?t } [ ?n := COUNT(*) ] }";
    let expected = even(99).map(|n| format!(":b{n} :r \"1\"")).collect();
    assert_facts(&data, rule, &expected);
    assert_facts(":x :p 'a' .", rule, &set([]));
}
