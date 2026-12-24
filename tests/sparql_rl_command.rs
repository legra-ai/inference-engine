//! `--rules` with files of SPARQL 1.2 RL rules.
#![cfg(feature = "cli")]
use std::collections::BTreeSet;

mod sparql_rl_command_support;
use sparql_rl_command_support::{Scene, about, set};

const INFERRED: [&str; 2] = ["--emit", "inferred"];

const FAMILY: &str = ":a :parent :b . :b :parent :c . :c :parent :d .";
const ANCESTORS: &str = "RULE { ?x :ancestor ?y } WHERE { ?x :parent ?y }
    RULE { ?x :ancestor ?z } WHERE { ?x :ancestor ?y . ?y :parent ?z }";

#[test]
fn a_file_replaces_the_default_rules() {
    let scene = Scene::new(&[
        ("d.ttl", FAMILY),
        ("r.srl", ANCESTORS),
        ("plain", ANCESTORS),
    ]);
    let expected = set([
        ":a :ancestor :b",
        ":a :ancestor :c",
        ":a :ancestor :d",
        ":b :ancestor :c",
        ":b :ancestor :d",
        ":c :ancestor :d",
    ]);
    for file in ["r.srl", "./plain", "r.srl,r.srl"] {
        let found = scene.facts(&[&INFERRED[..], &["--rules", file, "d.ttl"]].concat());
        assert_eq!(found, expected, "{file}");
    }
}

#[test]
fn everything_of_positive_rules_runs() {
    let scene = Scene::new(&[
        (
            "d.ttl",
            ":a :p :b . :b :p :c . :a :says <<( :b :q <<( :c :q 5 )>> )>> . :a :n 1 , \"x\"@en .",
        ),
        (
            "r.srl",
            "DATA { :data :n 7 , true . _:b :of _:b , <relative> }
            RULE { ?x :path ?z . ?z :back ?x } WHERE { ?x :p/:p ?z }
            RULE { ?y :inverse ?x } WHERE { ?y ^:p ?x }
            RULE { ?x :quotes ?s , ?n } WHERE { ?x :says <<( ?s :q <<( ?o :q ?n )>> )>> }
            RULE { ?x :one \"yes\"@EN , 01 } WHERE { ?x :n 1 , \"x\"@en }
            RULE { ?x :states <<( :s :p 1 )>> } WHERE { ?x :n 7 }
            RULE { ?x :read ?o } WHERE { ?x :states <<( :s :p ?o )>> }",
        ),
    ]);
    let found = scene.facts(&[&INFERRED[..], &["--rules", "r.srl", "d.ttl"]].concat());
    assert_eq!(
        found,
        set([
            ":data :n \"7\"",
            ":data :n \"true\"^^xsd:boolean",
            "_:rules_0.b :of _:rules_0.b",
            "_:rules_0.b :of file:///relative",
            ":a :path :c",
            ":c :back :a",
            ":b :inverse :a",
            ":c :inverse :b",
            ":a :quotes :b",
            ":a :quotes \"5\"",
            ":a :one \"yes\"@en",
            ":a :one \"01\"",
            ":data :states <<( :s :p \"1\" )>>",
            ":data :read \"1\"",
        ])
        .into_iter()
        .map(|fact| fact.replace("<<", "").replace(">>", ""))
        .collect()
    );
}

#[test]
fn each_graph_is_its_own() {
    let scene = Scene::new(&[(
        "r.srl",
        "DATA { :b :parent :c } RULE { ?x :grandparent ?z } WHERE { ?x :parent/:parent ?z }",
    )]);
    let quad = |graph: &str| {
        format!("<http://example.org/a> <http://example.org/parent> <http://example.org/b> {graph}")
    };
    scene.write("d.nq", &[quad("<urn:g> .\n"), quad("<urn:h> .\n")].concat());
    let run = [&INFERRED[..], &["--rules", "r.srl"]].concat();
    let found = scene.facts(&[&run[..], &["d.nq"]].concat());
    // The default graph has no statement, so there is nothing to reason over.
    assert_eq!(
        found,
        set([
            ":b :parent :c urn:g",
            ":a :grandparent :c urn:g",
            ":b :parent :c urn:h",
            ":a :grandparent :c urn:h",
        ])
    );
    // No input at all is one empty graph.
    scene.write("empty.nq", "");
    for rules in ["r.srl", "r.srl,owl2-rl"] {
        let found = scene.facts(&["--rules", rules, "empty.nq"]);
        assert!(found.contains(":b :parent :c"), "{rules}: {found:?}");
    }
}

/// A blank node label belongs to one file, and never names one of the input.
#[test]
fn several_files_are_one_rule_set() {
    let scene = Scene::new(&[
        ("d.ttl", "_:b :in :input ."),
        (
            "1.srl",
            "DATA { _:b :in :first } RULE { ?x :second ?y } WHERE { ?x :first ?y }",
        ),
        ("2.srl", "DATA { _:b :in :second . :s :first :o }"),
    ]);
    let once = scene.facts(&["--rules", "1.srl,2.srl", "d.ttl"]);
    let nodes: BTreeSet<_> = about(&once, ":in")
        .iter()
        .map(|fact| fact.split(' ').next().unwrap().to_owned())
        .collect();
    assert_eq!(nodes.len(), 3, "{once:?}");
    assert!(once.contains(":s :second :o"));
    let twice = scene.facts(&["--rules", "1.srl", "--rules", "2.srl", "d.ttl"]);
    assert_eq!(once, twice);
}

#[test]
fn what_cannot_run_is_refused_before_anything_runs() {
    let rules = [
        ("?x :q 1", "?x :p ?y NOT GROUND { ?x :r ?y }", "GROUND"),
        (
            "?x :q 1",
            "?x :p ?y NOT { ?x :r ?z FILTER (?z > ?y) }",
            "FILTER",
        ),
        ("?x :q 1", "?x :p ?y FILTER (?y > 1)", "FILTER"),
        ("?x :q ?z", "?x :p ?y SET (?z := ?y + 1)", "SET"),
        ("[] :q ?y", "?x :p ?y", "a blank node in the head"),
        (
            "?x :q <<( ?x :p ?y )>>",
            "?x :p ?y",
            "a triple term with a variable in the head",
        ),
        ("?x :q 1", "GROUND?x :p ?y", "GROUND"),
    ];
    let scene = Scene::new(&[("d.ttl", ":a :p 1 .")]);
    let refused = |rules: &str| {
        let message = scene.refusal(&["--rules", rules, "-o", "out.nq", "d.ttl"]);
        assert!(!scene.path().join("out.nq").exists(), "{rules}");
        message
    };
    for (head, body, construct) in rules {
        let body = match body.strip_prefix("GROUND") {
            Some(body) => format!("GROUND {{ {body} }}"),
            None => format!("{{ {body} }}"),
        };
        let rule = format!("PREFIX : <http://example.org/>\nRULE {{ {head} }}\nWHERE {body}");
        scene.write("r.srl", &rule);
        scene.write("good.srl", "");
        for rules in ["r.srl", "good.srl,r.srl", "owl2-rl,r.srl"] {
            let message = refused(rules);
            let expected = format!(
                "in the rule at line 2, column 1, {construct} is not supported yet when rules run"
            );
            assert!(message.contains("rule file r.srl: line "), "{message}");
            assert!(message.contains(&expected), "{message}");
        }
    }
    scene.write("r.srl", "RULE { ?x ?p } WHERE { }");
    let message = refused("r.srl");
    assert_eq!(message.matches("line 1, column ").count(), 1, "{message}");
    scene.write("r.srl", "IMPORTS <http://example.org/other>");
    assert!(refused("r.srl").contains("IMPORTS <http://example.org/other> is not supported yet"));
    assert!(refused("missing.srl").contains("rule file missing.srl: "));
    let unknown = refused("my-rules.dl");
    assert!(unknown.contains("my-rules.dl") && unknown.contains(".srl"));
}

/// The closure reports an ill-typed literal of the input. One in a rule is a mistake of
/// the rule.
#[test]
fn a_rule_cannot_state_an_ill_typed_literal_with_a_closure() {
    let scene = Scene::new(&[
        ("d.ttl", ":a :p 1 ."),
        (
            "r.srl",
            "RULE { ?x :q \"x\"^^xsd:integer } WHERE { ?x :p 1 }",
        ),
        (
            "data.srl",
            "DATA { :a :says <<( :a :p \"x\"^^xsd:integer )>> }",
        ),
        (
            "body.srl",
            "RULE { ?x :q 2 } WHERE { ?x :p \"x\"^^xsd:integer }",
        ),
    ]);
    let message = scene.refusal(&["--rules", "rdfs,r.srl", "d.ttl"]);
    assert!(
        message.contains("the rule at line 6, column 1 of r.srl states \"x\"^^"),
        "{message}"
    );
    let message = scene.refusal(&["--rules", "rdfs,data.srl", "d.ttl"]);
    assert!(message.contains("a DATA block states \"x\"^^"), "{message}");
    for arguments in [
        &["--rules", "r.srl"][..],
        &["--rules", "data.srl"],
        &["--rules", "rdfs,body.srl"],
        &["--rules", "rdfs,r.srl", "--ignore-datatype", "xsd:integer"],
    ] {
        assert!(!scene.facts(&[arguments, &["d.ttl"]].concat()).is_empty());
    }
}

/// Literals, containers and classes that only rules bring get what RDFS says of them.
#[test]
fn the_closure_covers_the_terms_of_rules() {
    let scene = Scene::new(&[
        ("d.ttl", ":a :p :b ."),
        ("r.srl", "RULE { ?x rdf:_7 5 . ?x a :C } WHERE { ?x :p ?y }"),
    ]);
    let found = scene.facts(&["--rules", "rdfs,r.srl", "d.ttl"]);
    for fact in [":a rdfs:member \"5\"", ":C rdf:type rdfs:Class"] {
        assert!(found.contains(fact), "{fact}: {found:#?}");
    }
}

/// `check` uses the rules of a file too, but they find nothing by themselves.
#[test]
fn check_takes_rule_files() {
    let scene = Scene::new(&[
        ("d.ttl", ":A owl:disjointWith :B . :a a :A ; :p 1 ."),
        ("r.srl", "RULE { ?x a :B } WHERE { ?x :p 1 }"),
    ]);
    let status = |rules| {
        scene
            .run(&["check", "--rules", rules, "d.ttl"])
            .status
            .code()
    };
    assert_eq!(status("owl2-rl"), Some(0));
    assert_eq!(status("owl2-rl,r.srl"), Some(1));
    assert_eq!(status("r.srl"), Some(2));
}

#[test]
fn metadata_describes_each_rule_file_as_a_plan() {
    let scene = Scene::new(&[("d.ttl", FAMILY), ("r.srl", ANCESTORS)]);
    let output = scene.run(&["--rules", "r.srl,rdfs", "d.ttl"]);
    let text = String::from_utf8(output.stdout).unwrap();
    let described = "<https://www.iana.org/assignments/media-types/application/sparql-rl>";
    let line = text.lines().find(|line| line.contains(described)).unwrap();
    let file = line.split(' ').next().unwrap();
    for (subject, predicate, object) in [
        ("", "http://www.w3.org/ns/prov#hadPlan", file),
        (file, "http://purl.org/dc/terms/title", "\"r.srl\""),
        (
            file,
            "http://www.w3.org/1999/02/22-rdf-syntax-ns#type",
            "<http://www.w3.org/ns/prov#Plan>",
        ),
        (
            "",
            "http://www.w3.org/ns/prov#hadPlan",
            "<urn:inference-engine:rules:rdfs>",
        ),
    ] {
        let statement = format!("{subject} <{predicate}> {object}");
        assert!(text.contains(&statement), "{statement}");
    }
    assert!(!text.contains(&format!("prov#used> {file}")));
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(errors.contains("rules=rdfs,r.srl;"), "{errors}");
    assert!(
        errors.contains("1 rule file: 2 rules, 0 data triples"),
        "{errors}"
    );
    let message = scene.refusal(&[
        "--rules",
        "r.srl",
        "-o",
        "r.srl",
        "--output-format",
        "nq",
        "d.ttl",
    ]);
    assert!(
        message.contains("output must not replace a rule file"),
        "{message}"
    );
}
