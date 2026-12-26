//! A `NOT` that later facts make false is a finding, and its graph goes without the rules.
#![cfg(feature = "cli")]
mod sparql_rl_command_support;
use sparql_rl_command_support::{Scene, about, set};
use std::{collections::BTreeSet, fmt::Write as _};

const KIND: &str = "data-quality#RuleOverturnedByLaterFacts>";
const RULE: &str = "RULE { ?x a :Independent ; :assists :Board } WHERE {
    ?x a :Person NOT { ?x :hasManager ?m } }";
/// Whoever assists somebody has a manager.
const ASSISTS: &str = ":assists rdfs:subPropertyOf :hasManager .";

fn violations(output: &[u8]) -> usize {
    let text = std::str::from_utf8(output).unwrap();
    text.lines().filter(|line| line.contains(KIND)).count()
}

#[test]
fn the_report_has_the_rule_and_the_fact() {
    let scene = Scene::new(&[
        ("d.ttl", &format!(":Bob a :Person . {ASSISTS}")),
        ("r.srl", RULE),
    ]);
    let folder = scene.path().canonicalize().unwrap();
    let rules = format!("rdfs,{}", folder.join("r.srl").display());
    let output = scene.run(&["--rules", &rules, "d.ttl"]);
    assert_eq!(output.status.code(), Some(1));
    let text = String::from_utf8(output.stdout).unwrap();
    let kind = text.lines().find(|line| line.contains(KIND)).unwrap();
    let result = kind.split(' ').next().unwrap();
    let about: Vec<_> = text
        .lines()
        .filter(|line| line.starts_with(result))
        .collect();
    for part in [
        "shacl#focusNode> <http://example.org/Bob>",
        "shacl#resultPath> <http://example.org/hasManager>",
        "shacl#value> <http://example.org/Board>",
        "shacl#resultSeverity> <http://www.w3.org/ns/shacl#Violation>",
        "the NOT of the rule at line 6, column 1 of r.srl when it ran",
    ] {
        assert!(
            about.iter().any(|line| line.contains(part)),
            "{part}: {about:#?}"
        );
    }
    assert!(text.contains("shacl#conforms> \"false\""));
    // A report says nothing about the folders of this computer.
    assert!(!text.contains(folder.to_str().unwrap()));
    assert!(!text.contains("Independent"));
}

#[test]
fn the_other_graphs_keep_the_conclusions() {
    let data = format!(
        ":good {{ :Ann a :Person . }} :bad {{ :Bob a :Person . {ASSISTS} }} :Cid a :Person .
         :worse {{ :Bob a :Person ; :knows :Eve . {ASSISTS} :knows rdfs:range :Person . }}"
    );
    let scene = Scene::new(&[("d.trig", &data), ("r.srl", RULE)]);
    for rules in ["rdfs,r.srl", "owl2-rl,r.srl", "rdfs-core,r.srl"] {
        for more in [&[][..], &["--max-memory", "1", "--workers", "1"]] {
            let arguments = [&["--rules", rules, "d.trig"], more].concat();
            let output = scene.run(&arguments);
            assert_eq!(output.status.code(), Some(1), "{rules}");
            assert_eq!(violations(&output.stdout), 2, "{rules}");
            let message = String::from_utf8(output.stderr).unwrap();
            assert_eq!(message.matches("no longer true").count(), 1, "{message}");
            assert!(
                message.contains("not applied to 1 other graph"),
                "{message}"
            );
            assert!(message.contains("2 graphs where later facts"), "{message}");
            let facts = Scene::read(output.stdout);
            let assists = facts
                .iter()
                .filter(|fact| fact.contains(" :assists :Board"));
            let assists: BTreeSet<_> = assists.cloned().collect();
            let expected = [":Ann :assists :Board :good", ":Cid :assists :Board"];
            assert_eq!(assists, set(expected), "{rules}");
            // What the named rules infer is there.
            assert!(facts.contains(":Eve rdf:type :Person :worse"), "{rules}");
        }
    }
}

#[test]
fn a_problem_of_the_conclusions_left_out_is_no_finding() {
    let data = format!(
        ":Bob a :Person , :Leader . {ASSISTS}
         :Independent owl:disjointWith :Leader . :Leader owl:disjointWith :Robot . :x a :Robot , :Leader ."
    );
    let scene = Scene::new(&[("d.ttl", &data), ("r.srl", RULE)]);
    let output = scene.run(&["--rules", "owl2-rl,r.srl", "d.ttl"]);
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        text.matches("data-quality#MemberOfDisjointClasses>")
            .count(),
        1
    );
    assert_eq!(text.matches(KIND).count(), 1);
    let message = String::from_utf8(output.stderr).unwrap();
    assert!(message.contains("2 data quality findings"), "{message}");
}

#[test]
fn without_a_report_the_message_and_the_status_stay() {
    let scene = Scene::new(&[
        ("d.ttl", &format!(":Bob a :Person . {ASSISTS}")),
        ("r.srl", RULE),
    ]);
    let named = scene.facts(&["--rules", "rdfs", "d.ttl"]);
    for more in [
        &["--no-quality"][..],
        &["--no-metadata"],
        &["--no-metadata", "-q"],
    ] {
        let output = scene.run(&[&["--rules", "rdfs,r.srl", "d.ttl"], more].concat());
        assert_eq!(output.status.code(), Some(1), "{more:?}");
        assert_eq!(violations(&output.stdout), 0, "{more:?}");
        let message = String::from_utf8(output.stderr).unwrap();
        assert!(message.contains("no longer true"), "{message}");
        if more[0] == "--no-metadata" {
            assert_eq!(Scene::read(output.stdout), named);
        }
    }
    // A check has the same finding. With the rule file alone nothing is wrong.
    let output = scene.run(&["check", "--rules", "rdfs,r.srl", "d.ttl"]);
    assert_eq!(
        (output.status.code(), violations(&output.stdout)),
        (Some(1), 1)
    );
    let alone = scene.facts(&["--rules", "r.srl", "d.ttl"]);
    assert_eq!(about(&alone, ":assists"), set([":Bob :assists :Board"]));
    // A strict run writes nothing that can be wrong.
    let output = scene.run(&["--rules", "rdfs,r.srl", "--strict", "d.ttl"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        !String::from_utf8(output.stdout)
            .unwrap()
            .contains("Independent")
    );
}

#[test]
fn many_graphs_can_have_such_a_rule() {
    let mut data = String::new();
    for n in 0..200 {
        writeln!(data, ":g{n} {{ :p{n} a :Person . {ASSISTS} }}").unwrap();
    }
    let scene = Scene::new(&[("d.trig", &data), ("r.srl", RULE)]);
    let output = scene.run(&["--rules", "rdfs,r.srl", "--max-memory", "1", "d.trig"]);
    assert_eq!(violations(&output.stdout), 200);
    let message = String::from_utf8(output.stderr).unwrap();
    assert!(message.contains("to 199 other graphs"), "{message}");
}
