//! Rule files together with the named rules: one fixpoint, and one term for equal ones.
#![cfg(feature = "cli")]
mod sparql_rl_command_support;
use sparql_rl_command_support::{Scene, about, set};

/// The conclusions of a file are premises of the named rules, and the other way round.
#[test]
fn files_and_named_rules_have_one_fixpoint() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":Dog rdfs:subClassOf :Animal . :rex a :Dog . :has a owl:SymmetricProperty .",
        ),
        (
            "r.srl",
            "RULE { ?x :has :life } WHERE { ?x a :Animal }
            RULE { ?x a :Thing } WHERE { :life :has ?x }
            RULE { :Thing rdfs:subClassOf :Any } WHERE { ?x a :Thing }",
        ),
    ]);
    for rules in ["owl2-rl,r.srl", "r.srl,rdfs,owl-relational"] {
        let found = scene.facts(&["--rules", rules, "d.ttl"]);
        for fact in [":rex :has :life", ":life :has :rex", ":rex rdf:type :Any"] {
            assert!(found.contains(fact), "{rules}: {fact}");
        }
    }
    let twice = scene.facts(&["--rules", "rdfs", "--rules", "r.srl", "d.ttl"]);
    assert!(!twice.contains(":rex rdf:type :Any"));
    assert!(twice.contains(":rex :has :life"));
}

/// Equal terms are one term for the rules of a file, in triple terms and literals too.
#[test]
fn equal_terms_are_one_term_for_rules() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":b owl:sameAs :b2 . :b2 :age 07 . :a :parent :b . :b2 :parent :c .
            :x :says <<( :b2 :p :q )>> . :y :says <<( :c :p <<( :b :p 01 )>> )>> .",
        ),
        (
            "r.srl",
            "RULE { ?x :grandparent ?z } WHERE { ?x :parent/:parent ?z }
            RULE { ?x :told ?s } WHERE { ?x :says <<( ?s :p ?o )>> . ?s :parent ?c }
            RULE { ?x :nested ?s } WHERE { ?x :says <<( ?t :p <<( ?s :p 1 )>> )>> }
            RULE { ?x :seven true } WHERE { ?x :age 7.0 }",
        ),
    ]);
    let expected = [
        ":a :grandparent :c",
        ":x :told :b",
        ":y :nested :b",
        ":b :seven \"true\"^^xsd:boolean",
    ];
    for rules in ["owl-equality,r.srl", "owl2-rl,r.srl"] {
        let found = scene.facts(&["--rules", rules, "--same-as", "expanded", "d.ttl"]);
        for fact in expected {
            assert!(found.contains(fact), "{rules}: {fact}");
            assert!(found.contains(&fact.replace(" :b", " :b2")), "{fact}");
        }
    }
    let apart = scene.facts(&["--rules", "r.srl", "d.ttl"]);
    assert!(expected.iter().all(|fact| !apart.contains(*fact)));
}

/// Rules can make terms equal, and the rules then run again for what that brings.
#[test]
fn rules_can_conclude_equality() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":a :id 1 ; :says <<( :x :p :y )>> . :b :alias :x . :b :knows :c .",
        ),
        (
            "r.srl",
            "RULE { ?x owl:sameAs ?y } WHERE { ?x :alias ?y }
            RULE { ?a :found ?c } WHERE { ?a :says <<( ?x :p :y )>> . ?x :knows ?c }",
        ),
    ]);
    let found = scene.facts(&["--rules", "owl-equality,r.srl", "d.ttl"]);
    assert!(found.contains(":a :found :c"), "{found:?}");
    let alone = scene.facts(&["--rules", "r.srl", "d.ttl"]);
    assert_eq!(about(&alone, "owl:sameAs"), set([":b owl:sameAs :x"]));
    assert!(about(&alone, ":found").is_empty());
}

/// Two triple terms that are the same do not make four of their components.
#[test]
fn components_of_equal_triple_terms_are_not_mixed() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":x :says <<( :a :p :b )>> . :y :says <<( :c :p :d )>> .
            :x :id :one . :y :id :one . :says a owl:FunctionalProperty .
            :id a owl:InverseFunctionalProperty .",
        ),
        (
            "r.srl",
            "RULE { ?s :pair ?o } WHERE { ?x :says <<( ?s :p ?o )>> }",
        ),
    ]);
    let found = scene.facts(&["--rules", "owl-equality,r.srl", "d.ttl"]);
    assert_eq!(about(&found, ":pair"), set([":a :pair :b", ":c :pair :d"]));
}

/// Lists of a file are lists like those of the input, and what its rules state can
/// contradict the data.
#[test]
fn data_and_conclusions_of_a_file_are_read_by_all_named_rules() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":a :parent :b . :b :brother :c . :Living owl:disjointWith :Dead .
            :a a :Living ; :diedIn 1900 .",
        ),
        (
            "r.srl",
            "DATA { :uncle owl:propertyChainAxiom ( :parent :brother ) }
            RULE { ?x a :Dead } WHERE { ?x :diedIn ?year }",
        ),
    ]);
    let found = scene.facts(&["--rules", "owl2-rl,r.srl", "d.ttl"]);
    assert!(found.contains(":a :uncle :c"));
    assert!(found.contains(":a rdf:type :Dead"));
    let strict = scene.run(&["--strict", "--rules", "owl2-rl,r.srl", "d.ttl"]);
    assert_eq!(strict.status.code(), Some(1));
    let message = String::from_utf8(strict.stderr).unwrap();
    assert!(message.contains("a disjoint class"), "{message}");
}

/// A literal has a type for the named rules, and no fact of RDF says so.
#[test]
fn rules_work_on_rdf() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":a :p 5 ; :q :b . :p rdfs:range :C . :q rdfs:range :C .",
        ),
        (
            "r.srl",
            "RULE { :c :is ?x } WHERE { ?x a :C }
            RULE { ?x :untyped ?y } WHERE { ?x ?p ?y . :p :of ?p NOT { ?y a :C } }
            RULE { ?y :turned ?x } WHERE { ?x ?p ?y . :p :of ?p }
            RULE { ?x :back :b } WHERE { ?y :turned ?x }
            RULE { :c :many ?n } WHERE { GROUP { ?x a :C } [ ?n := COUNT(*) ] }
            DATA { :p :of :p , :q . 5 :turned :wrong }",
        ),
    ]);
    for rules in ["rdfs-core,r.srl", "rdfs,r.srl", "owl2-rl,r.srl"] {
        let found = scene.facts(&["--rules", rules, "d.ttl"]);
        for (property, expected) in [
            (":is", ":c :is :b"),
            (":untyped", ":a :untyped \"5\""),
            (":turned", ":b :turned :a"),
            (":back", ":a :back :b"),
            (":many", ":c :many \"1\""),
        ] {
            assert_eq!(about(&found, property), set([expected]), "{rules}");
        }
    }
}
