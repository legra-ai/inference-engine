//! `NOT` in rule files, alone and with the named rules, through the command.
#![cfg(feature = "cli")]
mod sparql_rl_command_support;
use sparql_rl_command_support::{Scene, about, set};
use std::collections::BTreeSet;

/// What the rules say with some property, for large and for next to no memory.
fn found(scene: &Scene, rules: &str, property: &str) -> BTreeSet<String> {
    let arguments = ["--rules", rules, "--emit", "inferred", "d.ttl"];
    let found = scene.facts(&arguments);
    let small = scene.facts(&[&["--max-memory", "1"], &arguments[..]].concat());
    assert_eq!(small, found);
    about(&found, property)
}

/// What is inside a `NOT` can depend on any number of values from outside.
#[test]
fn not_depends_on_none_to_many_values() {
    let data = ":a :p :x ; :q :y ; :r :z . :b :p :x ; :q :y ; :r :w . :c :p :v ; :q :u ; :r :t .
        :x :y [ :of :z ] . :on :is 1 .";
    let body = "?s :p ?x ; :q ?y ; :r ?z";
    for (not, expected) in [
        ("NOT { :on :is ?any }", ""),
        ("NOT { :off :is ?any }", "abc"),
        ("NOT { ?any :p ?x . ?any :r :w }", "c"),
        ("NOT { ?s :r :w }", "ac"),
        ("NOT { ?x :y ?any }", "c"),
        ("NOT { ?x :y [ :of ?z ] }", "bc"),
        ("NOT { ?s :p ?x ; :q ?y ; :r ?z }", ""),
        ("NOT { ?s :p ?x ; :q ?y ; :r ?z ; :t ?s }", "abc"),
        // Every NOT has to be true.
        ("NOT { ?s :r :w } NOT { ?s :r :t }", "a"),
        ("NOT { }", ""),
    ] {
        let rule = format!("RULE {{ ?s :ok 1 }} WHERE {{ {body} {not} }}");
        let scene = Scene::new(&[("d.ttl", data), ("r.srl", &rule)]);
        let expected = expected.chars().map(|name| format!(":{name} :ok \"1\""));
        assert_eq!(found(&scene, "r.srl", ":ok"), expected.collect(), "{not}");
    }
}

/// A variable is one from outside only if something before the `NOT` gives it a value.
#[test]
fn only_values_from_before_a_not_limit_it() {
    let scene = Scene::new(&[
        ("d.ttl", ":a :p :x . :b :p :y . :c :r :x ."),
        (
            "r.srl",
            "RULE { ?s :one 1 } WHERE { ?s :p ?o NOT { ?any :r ?o } }
            RULE { ?s :two 1 } WHERE { NOT { ?any :r :q } ?s :p ?o }
            RULE { ?s :three 1 } WHERE { NOT { ?any :r :x } ?s :p ?o }",
        ),
    ]);
    assert_eq!(found(&scene, "r.srl", ":one"), set([":b :one \"1\""]));
    assert_eq!(found(&scene, "r.srl", ":two").len(), 2);
    assert!(found(&scene, "r.srl", ":three").is_empty());
}

#[test]
fn paths_and_triple_terms_can_stand_in_a_not() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":a :in :b . :b :in :c . :d :in :e . :f :has :d . :says :x 1 .
            :t :says <<( :a :in :b )>> . :u :says <<( :a :in <<( :d :in :e )>> )>> .",
        ),
        (
            "r.srl",
            "RULE { ?x :shallow 1 } WHERE { ?x :in ?y NOT { ?x :in/:in ?z } }
            RULE { ?x :free 1 } WHERE { ?x :in ?y NOT { ?x ^:has ?z } }
            RULE { ?x :unsaid 1 } WHERE { ?x :in ?y NOT { ?t :says <<( ?x :in ?y )>> } }
            RULE { ?x :deep 1 } WHERE { ?x :in ?y
                NOT { ?t :says <<( ?z :in <<( ?x :in ?y )>> )>> } }
            RULE { ?t :other 1 } WHERE { ?t :says ?said NOT { ?t :says <<( :a :in :b )>> } }",
        ),
    ]);
    let names = |property| -> String {
        let found = found(&scene, "r.srl", property);
        found.iter().map(|fact| &fact[1..2]).collect()
    };
    assert_eq!(names(":shallow"), "bd");
    assert_eq!(names(":free"), "ab");
    assert_eq!(names(":unsaid"), "bd");
    assert_eq!(names(":deep"), "ab");
    assert_eq!(names(":other"), "u");
}

/// Each layer is complete before a `NOT` about it is evaluated, whatever the order of the
/// text.
#[test]
fn layers_are_complete_before_a_not_reads_them() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":a :next :b . :b :next :c . :c :next :d . :x :next :y . :a a :Start .",
        ),
        (
            "r.srl",
            "RULE { ?x :end true } WHERE { ?x a :Lost NOT { ?x :next ?y } }
            RULE { ?x a :Lost } WHERE { ?any :next ?x NOT { ?x a :Reached } }
            RULE { ?y a :Reached } WHERE { ?x a :Reached ; :next ?y }
            RULE { ?x a :Reached } WHERE { ?x a :Start }",
        ),
    ]);
    let lost = found(&scene, "r.srl", "rdf:type");
    assert!(lost.contains(":y rdf:type :Lost") && lost.contains(":d rdf:type :Reached"));
    assert_eq!(lost.iter().filter(|fact| fact.contains(":Lost")).count(), 1);
    assert_eq!(
        found(&scene, "r.srl", ":end"),
        set([":y :end \"true\"^^xsd:boolean"])
    );
}

#[test]
fn a_not_cannot_have_another_one_or_depend_on_itself() {
    let scene = Scene::new(&[("d.ttl", ":a :p 1 .")]);
    for (body, expected) in [
        (
            "?x :p ?y NOT { ?x :r ?z NOT { ?z :p 1 } }",
            "NOT can contain nothing else",
        ),
        (
            "?x :p ?y NOT { ?x :q ?z }",
            "reads what it concludes itself",
        ),
    ] {
        scene.write(
            "r.srl",
            &format!("PREFIX : <http://example.org/>\nRULE {{ ?x :q 1 }} WHERE {{ {body} }}"),
        );
        let message = scene.refusal(&["--rules", "r.srl", "d.ttl"]);
        assert!(message.contains(expected), "{message}");
        assert!(message.contains("line 2, column "), "{message}");
    }
}

/// Each graph is one of its own, and also a graph without a fact for the rule.
#[test]
fn a_not_reads_its_own_graph() {
    let scene = Scene::new(&[
        (
            "d.trig",
            ":a :p 1 . :g { :a :p 1 ; :r 1 } :h { :b :p 1 . :a :r 1 }",
        ),
        (
            "r.srl",
            "RULE { ?x :ok 1 } WHERE { ?x :p 1 NOT { ?x :r ?y } }
            RULE { :no :fact :here } WHERE { NOT { ?x :r ?y } }",
        ),
    ]);
    let found = scene.facts(&["--rules", "r.srl", "--emit", "inferred", "d.trig"]);
    let expected = [":a :ok \"1\"", ":b :ok \"1\" :h", ":no :fact :here"];
    assert_eq!(found, set(expected));
}

/// Equal terms are one term in a `NOT` too, and literals with one value are one literal.
#[test]
fn equal_terms_match_in_a_not() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":a :p :b ; :age 07 . :c :r :b2 . :b2 owl:sameAs :b . :d :p :e ; :age 8 .
            :t :says <<( :b2 :is 01 )>> . :pair :of :a , :d .",
        ),
        (
            "r.srl",
            "RULE { ?x :plain 1 } WHERE { ?x :p ?y NOT { ?z :r ?y } }
            RULE { ?x :seven 1 } WHERE { :pair :of ?x NOT { ?x :age 7.0 } }
            RULE { ?x :said 1 } WHERE { ?x :p ?y NOT { :t :says <<( ?y :is 1 )>> } }",
        ),
    ]);
    for property in [":plain", ":seven", ":said"] {
        for rules in ["owl-equality,r.srl", "owl2-rl,r.srl"] {
            let found = found(&scene, rules, property);
            // The output writes the number 1 as the data does.
            let is_d = |fact: &String| fact.starts_with(":d ");
            assert!(
                found.len() == 1 && found.iter().all(is_d),
                "{rules}: {found:?}"
            );
        }
        assert_eq!(found(&scene, "r.srl", property).len(), 2);
    }
}

/// What the named rules conclude from the input is known before a `NOT` is evaluated.
#[test]
fn a_not_sees_what_named_rules_conclude() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":Cat rdfs:subClassOf :Animal . :tom a :Cat . :rock a :Thing . :tom :likes :jerry .
            :likes rdfs:domain :Friendly .",
        ),
        (
            "r.srl",
            "RULE { ?x a :Lifeless } WHERE { ?x a ?class NOT { ?x a :Animal } }
            RULE { ?x a :Grumpy } WHERE { ?x a :Lifeless NOT { ?x a :Friendly } }",
        ),
    ]);
    for rules in ["rdfs,r.srl", "r.srl,owl2-rl", "rdfs-subclass,r.srl"] {
        let found = found(&scene, rules, "rdf:type");
        assert!(found.contains(":rock rdf:type :Lifeless"), "{rules}");
        assert!(found.contains(":rock rdf:type :Grumpy"), "{rules}");
        assert!(!found.contains(":tom rdf:type :Lifeless"), "{rules}");
    }
}

/// A named rule can make a `NOT` wrong with the conclusion of the rule that has it. The run
/// then stops and says which rule and which fact.
#[test]
fn a_not_that_becomes_wrong_ends_the_run() {
    let cases = [
        // By a conclusion.
        (
            ":Safe rdfs:subClassOf :Risky . :a a :Item .",
            "RULE { ?x a :Safe } WHERE { ?x a :Item NOT { ?x a :Risky } }",
            ["rdfs,r.srl", "owl2-rl,r.srl", "rdfs-subclass,r.srl"],
            ["a> <", "#type> <http://example.org/Risky>"],
        ),
        // Two patterns, of which one is new.
        (
            ":Safe rdfs:subClassOf :Risky . :a a :Item ; :near :b . :b :hot 1 .",
            "RULE { ?x a :Safe } WHERE { ?x a :Item NOT { ?x a :Risky ; :near/:hot ?any } }",
            ["rdfs,r.srl", "owl2-rl,r.srl", "rdfs-subclass,r.srl"],
            ["org/Risky>", "org/hot>"],
        ),
        // Because two terms become equal.
        (
            ":a :alias :b . :b :blocked true .",
            "RULE { ?x owl:sameAs ?y } WHERE { ?x :alias ?y NOT { ?x :blocked true } }",
            [
                "owl-equality,r.srl",
                "owl2-rl,r.srl",
                "rdfs,owl-equality,r.srl",
            ],
            ["org/blocked>", "true"],
        ),
        // The same with more values from outside than fit in a row.
        (
            ":a :alias :b ; :in :c ; :on :d . :b :x :e . :e :of :c ; :to :d .",
            "RULE { ?x owl:sameAs ?y } WHERE { ?x :alias ?y ; :in ?c ; :on ?d
                NOT { ?x :x ?e . ?e :of ?c ; :to ?d } }",
            [
                "owl-equality,r.srl",
                "owl2-rl,r.srl",
                "rdfs,owl-equality,r.srl",
            ],
            ["org/x>", "org/to>"],
        ),
    ];
    for (data, rule, rules, facts) in cases {
        let scene = Scene::new(&[
            ("d.ttl", data),
            (
                "r.srl",
                &format!("RULE {{ ?x :q 1 }} WHERE {{ ?x :p 1 }}\n{rule}"),
            ),
        ]);
        for rules in rules {
            for more in [&[][..], &["--strict"], &["--max-memory", "1"]] {
                if more == ["--strict"] && rules.starts_with("rdfs-subclass") {
                    // These rules find no contradiction, so there is nothing to be strict about.
                    continue;
                }
                let arguments = [&["--rules", rules, "-o", "out.nq", "d.ttl"], more].concat();
                let output = scene.run(&arguments);
                let message = String::from_utf8(output.stderr).unwrap();
                assert_eq!(output.status.code(), Some(1), "{rules}: {message}");
                assert!(
                    message.contains(
                        "the rule at line 7, column 1 of r.srl used a NOT that is no longer true"
                    ),
                    "{message}"
                );
                assert!(message.contains("in the default graph"), "{message}");
                assert!(message.contains("Run the other rules first"), "{message}");
                for fact in facts {
                    assert!(message.contains(fact), "{fact}: {message}");
                }
                assert_eq!(
                    message.contains("and the run stopped"),
                    more == ["--strict"],
                    "{message}"
                );
            }
        }
        // The first way out that the message gives.
        let named = rules[0].trim_end_matches(",r.srl");
        let first = scene.run(&["--rules", named, "--no-metadata", "-o", "one.nq", "d.ttl"]);
        assert!(first.status.success());
        assert!(scene.run(&["--rules", "r.srl", "one.nq"]).status.success());
    }
}

/// A conclusion that nothing contradicts is no problem, also when terms become equal later.
#[test]
fn a_not_that_stays_true_does_not_end_the_run() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":a :alias :b . :b :blocked false . :Safe rdfs:subClassOf :Known .
            :a a :Item . :c a :Item , :Known .",
        ),
        (
            "r.srl",
            "RULE { ?x owl:sameAs ?y } WHERE { ?x :alias ?y NOT { ?x :blocked true } }
            RULE { ?x a :Safe } WHERE { ?x a :Item NOT { ?x a :Risky } }",
        ),
    ]);
    let found = scene.facts(&["--rules", "owl2-rl,r.srl", "d.ttl"]);
    for fact in [
        ":b owl:sameAs :a",
        ":a rdf:type :Known",
        ":c rdf:type :Safe",
    ] {
        assert!(found.contains(fact), "{fact}: {found:?}");
    }
}
