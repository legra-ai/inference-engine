//! A join calculates the value of a `SET` before it reads the pattern that has it. That changes
//! how the answer is found, and never what it is.
#![cfg(feature = "cli")]
mod sparql_rl_command_support;
use sparql_rl_command_support::{Scene, set};
use std::{collections::BTreeSet, fmt::Write};

/// Each set of options has to find the same.
const OPTIONS: [&str; 3] = ["--workers 1", "--workers 8", "--workers 2 --max-memory 1"];

/// Runs a rule file, with OWL 2 RL if `sets` has its name. Gives the facts of its own rules.
fn derived(data: &str, rules: &str, sets: &str, more: &[&str]) -> BTreeSet<String> {
    let scene = Scene::new(&[("d.ttl", data), ("r.srl", rules)]);
    let mut all: Option<BTreeSet<String>> = None;
    for options in OPTIONS {
        let mut args = vec!["d.ttl", "--rules", sets, "--emit", "inferred"];
        args.extend(options.split(' ').chain(more.iter().copied()));
        let mut found = scene.facts(&args);
        found.retain(|fact| fact.contains(" :r "));
        if let Some(all) = &all {
            assert_eq!(*all, found, "{rules} {options}");
        }
        all = Some(found);
    }
    all.unwrap()
}
/// A pattern has the value if it is the same term, or an equal one for the numeric identity.
#[test]
fn values_that_are_equal_for_a_lookup() {
    let rule = "RULE { ?x :r ?z } WHERE { ?x :n ?n . SET (?k := ?n + 0) ?z :at ?k }";
    let data = ":x :n 1 . :int :at 1 . :zero :at '01'^^xsd:integer . :decimal :at 1.0 .
        :double :at 1.0e0 . :float :at '1'^^xsd:float . :text :at '1' .";
    let owl = "owl2-rl,r.srl";
    let term = set([":x :r :int"]);
    let integers = set([":x :r :int", ":x :r :zero"]);
    let decimals = &integers | &set([":x :r :decimal"]);
    let numbers = &decimals | &set([":x :r :double", ":x :r :float"]);
    assert_eq!(derived(data, rule, "r.srl", &[]), term);
    for (identity, expected) in [
        ("xsd-strict", integers),
        ("xsd-value-spaces", decimals),
        ("exact-number", numbers),
    ] {
        let more = ["--numeric-identity", identity];
        assert_eq!(derived(data, rule, owl, &more), expected, "{identity}");
    }
    // Two time zones, the case of a language tag, and what is no number.
    let rule = "RULE { ?x :r ?z } WHERE { ?x :time ?t . SET (?k := xsd:dateTime(?t)) ?z :at ?k }
        RULE { ?x :r ?z } WHERE { ?x :word ?t . SET (?k := STRLANG(?t, 'EN')) ?z :at ?k }
        RULE { ?x :r ?z } WHERE { ?x :nan ?t . SET (?k := xsd:double(?t)) ?z :at ?k }";
    let data = ":a :time '2020-01-01T00:00:00Z' . :b :word 'hi' . :c :nan 'NaN' .
        :z :at '2020-01-01T00:00:00Z'^^xsd:dateTime . :plus :at '2020-01-01T02:00:00+02:00'^^xsd:dateTime .
        :local :at '2020-01-01T00:00:00'^^xsd:dateTime . :tag :at 'hi'@en . :other :at 'hi'@en-GB .
        :nan :at 'NaN'^^xsd:double . :float :at 'NaN'^^xsd:float .";
    let terms = set([":a :r :z", ":b :r :tag", ":c :r :nan"]);
    for sets in ["r.srl", owl] {
        assert_eq!(derived(data, rule, sets, &[]), terms, "{sets}");
    }
}
/// Without a value there is no match, whether a pattern has the variable or not.
#[test]
fn a_set_without_a_value_before_a_pattern() {
    let rule = "RULE { ?x :r ?z } WHERE { ?x :n ?n . SET (?k := 6 / ?n) ?z :at ?k }";
    let data =
        ":a :n 2 . :b :n 0 . :c :n 'text' . :d :n 4 . :z :at 3.0 . :y :at 0 . :w :at 'text' .";
    let owl = derived(data, rule, "owl2-rl,r.srl", &[]);
    assert_eq!(owl, set([":a :r :z"]));
}
#[test]
fn sets_filters_and_absences_between_patterns() {
    let data = ":a :n 1 . :b :n 2 . :c :n 3 . :one :at 2 . :two :at 3 . :three :at 4 .
        :four :at 6 . :one :also 2 . :two :also 9 . :two :not 3 .";
    for (body, expected) in [
        // The second one reads the first, and only a pattern needs the second.
        (
            "?x :n ?n . SET (?a := ?n + 1) SET (?k := ?a + ?a - ?n - 1) ?z :at ?k",
            set([":a :r :one", ":b :r :two", ":c :r :three"]),
        ),
        // One value for two patterns.
        (
            "?x :n ?n . SET (?k := ?n + 1) ?z :at ?k . ?z :also ?k",
            set([":a :r :one"]),
        ),
        (
            "?x :n ?n . SET (?k := ?n + 1) FILTER (?k > 2) ?z :at ?k",
            set([":b :r :two", ":c :r :three"]),
        ),
        (
            "?x :n ?n . SET (?k := ?n + 1) NOT { ?y :not ?k } ?z :at ?k",
            set([":a :r :one", ":c :r :three"]),
        ),
        // The first filter has a variable of the pattern that the last one gives a value.
        (
            "?x :n ?n . SET (?k := ?n + 1) ?z :at ?v . FILTER (?v > 2) SET (?j := ?k + 0)
                FILTER (sameTerm(?j, ?v))",
            set([":b :r :two", ":c :r :three"]),
        ),
        (
            "?x :n ?n . ?z :at ?v . SET (?k := ?n + 1) FILTER (?k != 2)
                GROUP BY ?k { ?y :at ?k } [ ?c := COUNT(*) ] FILTER (sameTerm(?k, ?v))",
            set([":b :r :two", ":c :r :three"]),
        ),
        // The value stands before a pattern that does not have it.
        (
            "?x :n ?n . SET (?k := ?n + 1) ?z :also ?o . ?z :at ?k",
            set([":a :r :one", ":b :r :two"]),
        ),
    ] {
        let rule = format!("RULE {{ ?x :r ?z }} WHERE {{ {body} }}");
        assert_eq!(derived(data, &rule, "r.srl", &[]), expected, "{body}");
    }
}
/// The pattern has fewer rows, so the join starts there. What is calculated then has to be the
/// same as the value of the pattern, and cannot become it.
#[test]
fn a_join_that_starts_after_the_set() {
    let mut data = String::from(":n3 :at 4 . :n5 :at 7 . :n6 :at 'text' . :n7 :at 7 .");
    for n in 0..100 {
        writeln!(data, ":n{n} :n {n} ; :also {} .", n + 1).unwrap();
    }
    for (body, expected) in [
        ("?x :at ?k", set([":n3 :r 4"])),
        (
            "?x :at ?k . SET (?j := ?k + 0) ?x :also ?j",
            set([":n3 :r 4"]),
        ),
        ("FILTER (?k < 5) ?x :at ?k", set([":n3 :r 4"])),
        ("SET (?j := STR(?k)) ?x :at ?j", set([])),
    ] {
        let rule = format!("RULE {{ ?x :r ?k }} WHERE {{ ?x :n ?n . SET (?k := ?n + 1) {body} }}");
        let expected = expected.iter().map(|fact| fact.replace("r 4", "r \"4\""));
        let expected: BTreeSet<_> = expected.collect();
        for sets in ["r.srl", "owl2-rl,r.srl"] {
            assert_eq!(derived(&data, &rule, sets, &[]), expected, "{body} {sets}");
        }
    }
}
/// The value of `?s1` is needed in a pattern and in a group, and comes from a new node.
#[test]
fn a_set_that_reads_a_set_before_a_group() {
    let data = ":n2 :p1 '02'^^xsd:integer ; :p3 :n2 . :n3 :p1 :n2 . :n6 :p0 :n4 . :d0 :sub :p3 .";
    let rule = "RULE { ?x :r ?s2 } WHERE { ?x :p3 ?x . SET (?s0 := BNODE()) FILTER (?s0 < ?s0)
        ?s0 :p1 ?v2 . SET (?s1 := xsd:dateTime(STR(?s0))) ?s1 :p0 ?x .
        GROUP BY ?v2 ?s1 { ?v2 :p1 ?g2 } [ ?c2 := COUNT(*) ] SET (?s2 := sameTerm(?s0, ?s0)) }";
    assert_eq!(derived(data, rule, "r.srl", &[]), set([]));
}
/// Each match has a new node or text of its own, also inside a larger calculation.
#[test]
fn new_terms_before_a_pattern() {
    let data = ":a :n 1 . :b :n 1 . :c :n 2 . :one :at 1 . :two :at 1 . :three :at 2 .";
    let count = |value: &str| {
        let rule = format!(
            "RULE {{ ?z :r ?new }} WHERE {{ ?x :n ?n . SET (?new := {value})
                SET (?k := IF(isBlank(?new) || STRLEN(STR(?new)) > 5, ?n, 0)) ?z :at ?k }}"
        );
        let scene = Scene::new(&[("d.ttl", data), ("r.srl", &rule)]);
        OPTIONS.map(|options| {
            let mut args = vec!["d.ttl", "--rules", "r.srl", "--emit", "inferred"];
            args.extend(options.split(' '));
            let facts = scene.facts(&args);
            let value = |fact: &String| fact.rsplit(' ').next().unwrap().to_owned();
            let values: BTreeSet<_> = facts.iter().map(value).collect();
            (facts.len(), values.len())
        })
    };
    // Two nodes have the number 1, and two others are at it: four facts with two terms.
    for value in [
        "BNODE()",
        "STRUUID()",
        "UUID()",
        "CONCAT('new ', STRUUID())",
    ] {
        assert_eq!(count(value), [(5, 3); 3], "{value}");
    }
}
/// What a rule calculates is no part of the data, whose spellings the message is about.
#[test]
fn the_message_about_spellings_is_about_the_data() {
    let data = ":x :n '01'^^xsd:integer , 1 . :y :at 2.0 .";
    // The first rule gives another spelling of 2 as a fact, and the others only look for one.
    let rule = "RULE { ?x :r ?k } WHERE { ?x :n ?n . SET (?k := ?n + 1) }
        RULE { ?x :r ?z } WHERE { ?x :n ?n . SET (?k := ?n + 1.0e0) ?z :at ?k }
        RULE { ?x :r ?z } WHERE { ?x :n ?n . SET (?k := ?n + 1) ?z :at ?k }";
    let scene = Scene::new(&[("d.ttl", data), ("r.srl", rule)]);
    let args = ["d.ttl", "--rules", "owl2-rl,r.srl", "--no-metadata"];
    let output = scene.run(&[&args[..], &["--numeric-identity", "exact-number"]].concat());
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{errors}");
    assert!(
        errors.contains("1 value is written in several ways"),
        "{errors}"
    );
}
