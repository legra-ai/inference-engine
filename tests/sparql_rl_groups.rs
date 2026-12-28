//! `GROUP` in rule files, alone and together with named rules.
#![cfg(feature = "cli")]
mod sparql_rl_command_support;
use sparql_rl_command_support::{Scene, about, set};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

fn inferred(data: &str, rules: &str) -> BTreeSet<String> {
    let scene = Scene::new(&[("d.ttl", data), ("r.srl", rules)]);
    let arguments = ["--rules", "r.srl", "--emit", "inferred", "d.ttl"];
    let found = scene.facts(&arguments);
    let small = scene.facts(&[&["--max-memory", "1"], &arguments[..]].concat());
    assert_eq!(found, small);
    found
}

#[test]
fn each_function_reads_the_solutions_of_its_group() {
    let found = inferred(
        ":a :in :x ; :size 5 . :b :in :x ; :size 05 . :c :in :x ; :size 2 . :d :in :y ; :size 7 .
        :e :in :z .",
        "RULE { ?g :n ?n ; :kinds ?k ; :sum ?s ; :least ?l ; :most ?m } WHERE {
            GROUP BY ?g { ?x :in ?g ; :size ?v }
            [ ?n := COUNT(*), ?k := COUNT(DISTINCT ?v), ?s := SUM(?v), ?l := MIN(?v), ?m := MAX(?v) ]
        }",
    );
    assert_eq!(
        found,
        set([
            ":x :n \"3\"",
            // The terms 5 and 05 are two.
            ":x :kinds \"3\"",
            ":x :sum \"12\"",
            ":x :least \"2\"",
            ":x :most \"5\"",
            ":y :n \"1\"",
            ":y :kinds \"1\"",
            ":y :sum \"7\"",
            ":y :least \"7\"",
            ":y :most \"7\"",
        ])
    );
}
/// Without keys there is one group, whatever matches.
#[test]
fn a_group_without_keys_is_always_there() {
    let rules = "
        RULE { :all :n ?n } WHERE { GROUP { ?x :size ?v } [ ?n := COUNT(*) ] }
        RULE { :all :sum ?n } WHERE { GROUP { ?x :size ?v } [ ?n := SUM(?v) ] }
        RULE { :all :least ?n } WHERE { GROUP { ?x :size ?v } [ ?n := MIN(?v) ] }
        RULE { ?x :of ?n } WHERE { ?x :in ?g GROUP { ?y :size ?v } [ ?n := COUNT(*) ] }
        RULE { ?g :n ?n } WHERE { GROUP BY ?g { ?x :in ?g ; :size ?v } [ ?n := COUNT(*) ] }";
    // The least one of no values is an error, so there is no solution.
    assert_eq!(
        inferred(":a :in :x .", rules),
        set([":all :n \"0\"", ":all :sum \"0\"", ":a :of \"0\""])
    );
}
/// Something that is no number is an error in a sum, and leaves out only its own group.
#[test]
fn an_error_leaves_out_the_group() {
    let found = inferred(
        ":a :in :x ; :size 5 . :b :in :x ; :size 'big' . :c :in :y ; :size 2 .",
        "RULE { ?g :sum ?s ; :n ?n } WHERE {
            GROUP BY ?g { ?x :in ?g ; :size ?v } [ ?s := SUM(?v), ?n := COUNT(*) ] }
        RULE { ?g :most ?m } WHERE { GROUP BY ?g { ?x :in ?g ; :size ?v } [ ?m := MAX(?v) ] }",
    );
    assert_eq!(
        found,
        set([
            ":y :sum \"2\"",
            ":y :n \"1\"",
            ":x :most \"big\"",
            ":y :most \"2\"",
        ])
    );
}
/// Decimals and floating point numbers are added exactly, so their order does not matter.
#[test]
fn a_sum_does_not_depend_on_the_order() {
    let found = inferred(
        ":x :d 0.1 , 0.2 , 7 . :y :d 1e16 , 1.0 , -1e16 . :z :d 'INF'^^xsd:double , 1 .
        :w :d 'INF'^^xsd:double , '-INF'^^xsd:double .",
        "RULE { ?x :sum ?s } WHERE { GROUP BY ?x { ?x :d ?d } [ ?s := SUM(?d) ] }",
    );
    let sum = |name: &str| {
        let of: Vec<_> = found.iter().filter(|fact| fact.starts_with(name)).collect();
        assert_eq!(of.len(), 1, "{found:?}");
        of[0].clone()
    };
    assert!(sum(":x").contains("\"7.3\""), "{found:?}");
    assert!(sum(":y").to_lowercase().contains("\"1.0e0\""), "{found:?}");
    assert!(sum(":z").contains("\"INF\""), "{found:?}");
    assert!(sum(":w").contains("\"NaN\""), "{found:?}");
}
/// The results are values like others: for a condition, a pattern, a `NOT` and another group.
#[test]
fn the_rest_of_the_rule_uses_the_results() {
    let data =
        ":x :has :a , :b , :c ; :limit 2 ; :a :b . :y :has :a ; :limit 1 . :z :has :a , :b .";
    let found = inferred(
        data,
        "RULE { ?x :over ?n } WHERE {
            GROUP BY ?x { ?x :has ?v } [ ?n := COUNT(*) ] ?x :limit ?l FILTER(?n > ?l) }
        RULE { ?x :full ?n } WHERE {
            GROUP BY ?x { ?x :has ?v } [ ?n := COUNT(*) ] ?x :limit ?n }
        RULE { ?x :open ?n } WHERE {
            GROUP BY ?x { ?x :has ?v } [ ?n := COUNT(*) ] NOT { ?x :limit ?l FILTER(?l <= ?n) } }
        RULE { ?x :share ?t } WHERE {
            GROUP { ?y :has ?w } [ ?all := COUNT(*) ]
            GROUP BY ?x { ?x :has ?v } [ ?n := COUNT(*) ]
            SET(?t := CONCAT(STR(?n), '/', STR(?all))) }",
    );
    assert_eq!(
        found,
        set([
            ":x :over \"3\"",
            ":y :full \"1\"",
            ":z :open \"2\"",
            ":x :share \"3/6\"",
            ":y :share \"1/6\"",
            ":z :share \"2/6\"",
        ])
    );
}
/// A group is complete before a rule reads it, and what the rule concludes can be grouped too.
#[test]
fn groups_come_after_what_they_read() {
    let found = inferred(
        ":a :up :b . :b :up :c . :c :up :d .",
        "RULE { ?n :levels ?k } WHERE { GROUP BY ?n { ?x :above ?n } [ ?k := COUNT(*) ] }
        RULE { ?x :above ?y } WHERE { ?x :up ?y }
        RULE { ?x :above ?z } WHERE { ?x :above ?y . ?y :above ?z }
        RULE { :top :is ?m } WHERE { GROUP { ?n :levels ?k } [ ?m := MAX(?k) ] }",
    );
    assert_eq!(about(&found, ":above").len(), 6);
    assert_eq!(
        about(&found, ":levels"),
        set([":b :levels \"1\"", ":c :levels \"2\"", ":d :levels \"3\"",])
    );
    assert_eq!(about(&found, ":is"), set([":top :is \"3\""]));
}
/// Terms that are equal are one, so they count once.
#[test]
fn with_equality_equal_terms_are_one() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":x :has :a , :b , :c . :a owl:sameAs :b . :x :size 1 , 01 , 2 .",
        ),
        (
            "r.srl",
            "RULE { :things :n ?n } WHERE { GROUP { ?x :has ?v } [ ?n := COUNT(*) ] }
            RULE { :sizes :n ?n } WHERE { GROUP { ?x :size ?v } [ ?n := COUNT(DISTINCT ?v) ] }",
        ),
    ]);
    for (rules, things, sizes) in [("r.srl", 3, 3), ("owl-equality,r.srl", 2, 2)] {
        let found = scene.facts(&["--rules", rules, "d.ttl"]);
        let expected = [
            format!(":things :n \"{things}\""),
            format!(":sizes :n \"{sizes}\""),
        ];
        assert_eq!(about(&found, ":n"), expected.into(), "{rules}");
    }
}
/// Named rules can go on after a group was used. The run then checks the group again.
#[test]
fn a_group_that_changes_later_ends_the_run() {
    let cases = [
        // A new member, because of a conclusion of the rule itself.
        (
            ":Hot rdfs:subClassOf :Item . :a a :Item .",
            "RULE { :b a :Hot } WHERE { GROUP { ?x a :Item } [ ?n := COUNT(*) ] FILTER(?n = 1) }",
            &["rdfs,r.srl", "owl2-rl,r.srl"][..],
        ),
        // Two members become one.
        (
            ":x :has :a , :b .",
            "RULE { :a owl:sameAs :b } WHERE {
                GROUP BY ?x { ?x :has ?v } [ ?n := COUNT(*) ] FILTER(?n = 2) }",
            &["owl-equality,r.srl", "owl2-rl,r.srl"],
        ),
    ];
    for (data, rule, named) in cases {
        let scene = Scene::new(&[("d.ttl", data), ("r.srl", rule)]);
        for rules in named {
            for more in [&[][..], &["--max-memory", "1"]] {
                let arguments = [&["--rules", rules, "-o", "out.nq", "d.ttl"], more].concat();
                let output = scene.run(&arguments);
                let message = String::from_utf8(output.stderr).unwrap();
                assert_eq!(output.status.code(), Some(1), "{rules}: {message}");
                for part in [
                    "used a GROUP that has other solutions now",
                    "in the default graph",
                    "change the GROUP",
                ] {
                    assert!(message.contains(part), "{part}: {message}");
                }
            }
        }
    }
}
/// Groups that stay the same are no problem, whatever else is concluded.
#[test]
fn a_group_that_stays_the_same_does_not_end_the_run() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":Child rdfs:subClassOf :Person . :a a :Child . :b a :Person . :b :alias :c .",
        ),
        (
            "r.srl",
            "RULE { :people :n ?n } WHERE { GROUP { ?x a :Person } [ ?n := COUNT(*) ] }
            RULE { ?x owl:sameAs ?y } WHERE {
                ?x :alias ?y GROUP { ?p a :Person } [ ?n := COUNT(*) ] FILTER(?n = 2) }",
        ),
    ]);
    for rules in ["rdfs,r.srl", "owl2-rl,r.srl"] {
        let found = scene.facts(&["--rules", rules, "d.ttl"]);
        assert_eq!(about(&found, ":n"), set([":people :n \"2\""]), "{rules}");
    }
}
/// New terms inside a group count, and those of two rules are different ones.
#[test]
fn a_group_can_have_new_terms() {
    let scene = Scene::new(&[
        ("d.ttl", ":x :has :a , :b ."),
        (
            "r.srl",
            "RULE { ?x :n ?n ; :one ?m } WHERE {
            GROUP BY ?x { ?x :has ?v SET(?u := UUID()) }
            [ ?n := COUNT(DISTINCT ?u), ?m := MIN(?u) ] }
        RULE { ?x :other ?m } WHERE {
            GROUP BY ?x { ?x :has ?v SET(?u := UUID()) }
            [ ?n := COUNT(DISTINCT ?u), ?m := MIN(?u) ] FILTER(isIRI(?m)) }",
        ),
    ]);
    let found = scene.facts(&["--rules", "r.srl", "d.ttl"]);
    assert_eq!(about(&found, ":n"), set([":x :n \"2\""]));
    let term = |property: &str| {
        let fact = about(&found, property).pop_first().unwrap();
        fact.rsplit(' ').next().unwrap().to_owned()
    };
    assert_ne!(term(":one"), term(":other"));
}
/// Many values in groups of very different size, against a calculation that has them all in
/// memory.
#[test]
fn large_groups_match_a_calculation_in_memory() {
    let mut data = String::new();
    let mut groups: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    let mut state = 20_261_225_u64;
    for place in 0..30_000_u64 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let group = if place % 2 == 0 {
            0
        } else {
            (state >> 33) % 5_000
        };
        let value = (state >> 40) % 100_000;
        groups.entry(group).or_default().insert(value);
        writeln!(data, ":g{group} :v {value} .").unwrap();
    }
    let found = inferred(
        &data,
        "RULE { ?g :n ?n ; :sum ?s ; :least ?l ; :most ?m } WHERE {
            GROUP BY ?g { ?g :v ?v } [ ?n := COUNT(*), ?s := SUM(?v), ?l := MIN(?v), ?m := MAX(?v) ] }",
    );
    let expected = groups.iter().flat_map(|(group, values)| {
        let [least, most] = [values.first(), values.last()].map(|value| *value.unwrap());
        let results = [
            ("n", values.len() as u64),
            ("sum", values.iter().sum()),
            ("least", least),
            ("most", most),
        ];
        results.map(|(name, value)| format!(":g{group} :{name} \"{value}\""))
    });
    let expected: BTreeSet<_> = expected.collect();
    assert_eq!(found.len(), expected.len());
    assert!(
        found == expected,
        "{:?}",
        found.difference(&expected).next()
    );
}
/// `COUNT(DISTINCT *)` counts a node without a name like one with a name, as SPARQL makes a variable of it.
#[test]
fn distinct_solutions_can_differ_in_a_node_without_a_name() {
    let data = ":a :p :b , :c . :b :s :d . :c :s :d .";
    for (pattern, all, distinct) in [
        (":a :p/:s ?y", 2, 2),
        (":a :p _:m . _:m :s ?y", 2, 2),
        (":a :p ?m . ?m :s ?y", 2, 2),
        (":a :p [ :s ?y ]", 2, 2),
        (":a :p/:s :d", 2, 2),
        // Inside of `^` a sequence has only its ends.
        (":a ^(^:s/^:p) ?y", 2, 1),
        (":a :p/:s :absent", 0, 0),
    ] {
        let rules = format!(
            "RULE {{ :x :distinct ?n }} WHERE {{ GROUP {{ {pattern} }} [ ?n := COUNT(DISTINCT *) ] }}
            RULE {{ :y :all ?all ; :distinct ?n }} WHERE {{
                GROUP {{ {pattern} }} [ ?all := COUNT(*), ?n := COUNT(DISTINCT *) ] }}
            RULE {{ ?x :of ?n }} WHERE {{ ?x :p ?z GROUP BY ?x {{ {pattern} . ?x :p :b }}
                [ ?n := COUNT(DISTINCT *) ] }}"
        );
        let mut expected = set([]);
        expected.insert(format!(":x :distinct \"{distinct}\""));
        expected.insert(format!(":y :distinct \"{distinct}\""));
        expected.insert(format!(":y :all \"{all}\""));
        if all > 0 {
            expected.insert(format!(":a :of \"{distinct}\""));
        }
        assert_eq!(inferred(data, &rules), expected, "{pattern}");
    }
}
