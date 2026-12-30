//! The same for rules with node expressions.
use super::*;

/// A rule with an object for each target, and what else is about it.
fn triple_rule(predicate: &str, object: &str, rest: &str) -> String {
    let text = format!(
        "@prefix : <urn:> .
        @prefix sh: <{SH}> .
        @prefix shnex: <http://www.w3.org/ns/shacl-node-expr#> .
        @prefix sparql: <http://www.w3.org/ns/sparql#> .
        :S sh:targetClass :T ; sh:rule :R .
        :R a sh:TripleRule ; sh:predicate {predicate} ; sh:object {object} {rest} ."
    );
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("rules.ttl"), text).unwrap();
    let args = "rules.ttl --rules none --no-metadata --output-format nt";
    let args: Vec<_> = args.split(' ').collect();
    let output = command(directory.path(), &args);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    written(&output)
}

const OWN: &str = "[ shnex:pathValues :q ]";
const COUNT: &str = "[ shnex:count [ shnex:pathValues :q ] ]";
const EXISTS: &str = "[ shnex:exists [ shnex:pathValues :q ] ]";
const MANY: &str = "[ sparql:greater-than ( [ shnex:count [ shnex:pathValues :q ] ] 100 ) ]";
const ABSENT: &str = "[ shnex:pathValues :none ]";

#[tokio::test]
async fn calculated_values_without_end_are_told() {
    for object in [
        COUNT.to_owned(),
        format!("[ sparql:plus ( {COUNT} 1 ) ]"),
        format!("[ shnex:count [ shnex:concat ( {OWN} {OWN} ) ] ]"),
        format!("[ shnex:sum [ shnex:concat ( 1 {COUNT} ) ] ]"),
        format!("[ shnex:max [ shnex:concat ( 1 {COUNT} ) ] ]"),
        "[ shnex:sum [ shnex:concat ( 1 [ shnex:pathValues :n ] ) ] ]".to_owned(),
        format!("[ shnex:if {EXISTS} ; shnex:then {COUNT} ]"),
        format!("[ shnex:if [ shnex:exists {ABSENT} ] ; shnex:then 1 ; shnex:else {COUNT} ]"),
        format!("[ sparql:if ( {EXISTS} {COUNT} 0 ) ]"),
        format!("[ sparql:coalesce ( {ABSENT} {COUNT} ) ]"),
        format!(
            "[ sparql:coalesce ( {ABSENT} [ sparql:concat ( [ sparql:str ( {COUNT} ) ] ) ] ) ]"
        ),
    ] {
        let predicate = if object.contains(":n ") { ":n" } else { ":q" };
        let found = told(&triple_rule(predicate, &object, "")).await;
        assert_eq!(found, (vec![vec!["R".to_owned()]], false), "{object}");
    }
}

#[tokio::test]
async fn new_terms_that_are_targets_are_told() {
    for subject in [
        "[ sparql:bnode () ]".to_owned(),
        "[ sparql:uuid () ]".to_owned(),
        format!("[ sparql:coalesce ( {ABSENT} [ sparql:uuid () ] ) ]"),
        "[ shnex:if [ shnex:exists [ shnex:pathValues <http://www.w3.org/1999/02/22-rdf-syntax-ns#type> ] ] ; \
         shnex:then [ sparql:uuid () ] ]"
            .to_owned(),
    ] {
        let subject = format!("; sh:subject {subject}");
        let kind = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#type>";
        let found = told(&triple_rule(kind, ":T", &subject)).await;
        assert_eq!(found, (vec![vec!["R".to_owned()]], false), "{subject}");
    }
}

#[tokio::test]
async fn calculated_values_with_an_end_are_not_told() {
    for (predicate, object) in [
        (":found", COUNT.to_owned()),
        (":q", "[ sparql:uuid () ]".to_owned()),
        (
            ":q",
            format!("[ shnex:if {EXISTS} ; shnex:then [ sparql:uuid () ] ]"),
        ),
        (
            ":q",
            format!("[ sparql:coalesce ( {ABSENT} [ sparql:uuid () ] ) ]"),
        ),
        (
            ":one",
            "[ sparql:coalesce ( [ shnex:pathValues :one ] 1 ) ]".to_owned(),
        ),
        (":q", format!("[ sparql:logical-and ( {EXISTS} true ) ]")),
        // One of the nodes is no new node.
        (
            ":n",
            "[ shnex:max [ shnex:concat ( 1 [ shnex:pathValues :n ] ) ] ]".to_owned(),
        ),
        (
            ":total",
            "[ shnex:sum [ shnex:concat ( 1 [ shnex:pathValues :n ] ) ] ]".to_owned(),
        ),
        // The count only decides which value it is.
        (":q", MANY.to_owned()),
        (":q", format!("[ sparql:if ( {MANY} 1 2 ) ]")),
        (
            ":q",
            format!("[ shnex:if {MANY} ; shnex:then 1 ; shnex:else 2 ]"),
        ),
    ] {
        let found = told(&triple_rule(predicate, &object, "")).await;
        assert_eq!(found, (vec![], true), "{predicate} {object}");
    }
}
