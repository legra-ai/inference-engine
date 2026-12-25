//! `GROUND` in rule files: patterns that see only the input.
#![cfg(feature = "cli")]
mod sparql_rl_command_support;
use sparql_rl_command_support::{Scene, about, set};

/// A default value counts only for what the input says, not for what the rules conclude.
#[test]
fn a_default_depends_on_the_input_alone() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":a :miles 5 ; :km 8 . :b :miles 10 . :c :copies :b .",
        ),
        (
            "r.srl",
            "RULE { ?x :km ?k } WHERE { ?x :miles ?m NOT GROUND { ?x :km ?any } SET(?k := ?m * 2) }
            RULE { ?x :miles ?m } WHERE { ?x :copies ?y . ?y :miles ?m }
            RULE { ?x :input ?m } WHERE GROUND { ?x :miles ?m }
            RULE { :all :n ?n } WHERE GROUND { GROUP { ?x :miles ?m } [ ?n := COUNT(*) ] }",
        ),
    ]);
    for more in [&[][..], &["--max-memory", "1"]] {
        let arguments = [&["--rules", "r.srl", "--emit", "inferred", "d.ttl"], more].concat();
        assert_eq!(
            scene.facts(&arguments),
            set([
                ":b :km \"20\"",
                ":c :miles \"10\"",
                ":c :km \"20\"",
                ":a :input \"5\"",
                ":b :input \"10\"",
                ":all :n \"2\"",
            ])
        );
    }
}
/// The triples of `DATA` are not in the base graph, as the specification has it.
#[test]
fn data_blocks_are_not_in_the_base_graph() {
    let scene = Scene::new(&[
        ("d.ttl", ":a :p 1 ."),
        (
            "r.srl",
            "DATA { :b :p 2 }
            RULE { ?x :seen 1 } WHERE { ?x :p ?n }
            RULE { ?x :given 1 } WHERE GROUND { ?x :p ?n }
            RULE { ?x :added 1 } WHERE { ?x :p ?n NOT GROUND { ?x :p ?n } }",
        ),
    ]);
    let found = scene.facts(&["--rules", "r.srl", "--emit", "inferred", "d.ttl"]);
    assert_eq!(about(&found, ":seen").len(), 2);
    assert_eq!(about(&found, ":given"), set([":a :given \"1\""]));
    assert_eq!(about(&found, ":added"), set([":b :added \"1\""]));
}
/// Named rules conclude facts that `GROUND` does not see. A `NOT GROUND` stays true then, so
/// the run does not end with an error.
#[test]
fn what_named_rules_conclude_is_not_in_the_base_graph() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":Child rdfs:subClassOf :Person . :a a :Child . :b a :Person .",
        ),
        (
            "r.srl",
            "RULE { ?x :said 1 } WHERE GROUND { ?x a :Person }
            RULE { ?x :found 1 } WHERE { ?x a :Person NOT GROUND { ?x a :Person } }
            RULE { ?x a :Person } WHERE { ?x a :Child NOT GROUND { ?x a :Person } }",
        ),
    ]);
    for rules in ["rdfs,r.srl", "owl2-rl,r.srl"] {
        let found = scene.facts(&["--rules", rules, "d.ttl"]);
        assert_eq!(about(&found, ":said"), set([":b :said \"1\""]), "{rules}");
        assert_eq!(about(&found, ":found"), set([":a :found \"1\""]), "{rules}");
    }
}
/// The input says something about each name of a term.
#[test]
fn equal_terms_share_what_the_input_says() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":a owl:sameAs :b . :b :p 05 . :c :p 7 ; :says <<( :b :q 1 )>> .",
        ),
        (
            "r.srl",
            "RULE { :a :of ?v } WHERE GROUND { :a :p ?v }
            RULE { :five :is ?x } WHERE GROUND { ?x :p 5 }
            RULE { ?x :told ?n } WHERE GROUND { ?x :says <<( :a :q ?n )>> }
            RULE { ?x :lacks 1 } WHERE { ?x :p ?v NOT GROUND { ?x :p 5 } }",
        ),
    ]);
    let found = scene.facts(&["--rules", "owl-equality,r.srl", "d.ttl"]);
    assert_eq!(about(&found, ":of"), set([":a :of \"05\""]));
    assert_eq!(about(&found, ":is"), set([":five :is :a"]));
    assert_eq!(about(&found, ":told"), set([":c :told \"1\""]));
    assert_eq!(about(&found, ":lacks"), set([":c :lacks \"1\""]));
}
/// Each named graph has a base graph of its own.
#[test]
fn each_graph_has_its_own_input() {
    let scene = Scene::new(&[(
        "r.srl",
        "RULE { ?x :given true } WHERE GROUND { ?x :p ?y }
        RULE { ?y :p ?x } WHERE { ?x :p ?y }",
    )]);
    scene.write(
        "d.trig",
        "PREFIX : <http://example.org/>\n:g { :a :p :b } :h { :b :p :c }",
    );
    let output = scene.run(&["--rules", "r.srl", "--emit", "inferred", "d.trig"]);
    let text = String::from_utf8(output.stdout).unwrap();
    let given = text.lines().filter(|line| line.contains("org/given>"));
    let mut given: Vec<_> = given
        .map(|line| {
            let words: Vec<_> = line.split(' ').collect();
            (words[0].to_owned(), words[3].to_owned())
        })
        .collect();
    given.sort();
    let name = |name: &str| format!("<http://example.org/{name}>");
    assert_eq!(given, [(name("a"), name("g")), (name("b"), name("h"))]);
}
