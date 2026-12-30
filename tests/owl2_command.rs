//! Some W3C test cases of OWL 2 through the command, and what the documentation says about all.
//!
//! `owl2_conformance.rs` asks the library about each case.
#![cfg(feature = "cli")]
mod owl2_rl_support;
use owl2_conformance::{
    W3c,
    conformance_core::{index::CheckKind, known::KnownFailures, profile::ProfileToken},
};
use owl2_rl_support::Engine;
use std::collections::BTreeSet;
use tokio::io::AsyncReadExt;

/// The text of a document in N-Triples, which the crate has for each document in RDF/XML.
async fn document(suite: &W3c, case: &str, name: &str) -> String {
    let index = suite.suite().index();
    let mut cases = index.cases.iter();
    let case = cases.find(|known| known.id.as_str() == case).unwrap();
    let mut documents = case.documents.iter();
    let document = documents.find(|known| known.name.as_str() == name).unwrap();
    let mut text = String::new();
    let mut reader = suite.suite().open(document).await.unwrap();
    reader.read_to_string(&mut text).await.unwrap();
    text
}
/// Whether the command finds a contradiction.
fn is_refuted(premise: &str) -> bool {
    let output = Engine::run(&["check", "--rules", "owl2-rl"], premise);
    match output.status.code() {
        Some(0) => false,
        Some(1) => true,
        _ => panic!("{output:?}"),
    }
}
/// Whether each statement of a goal is in the output of the command. A blank node stands for any
/// term, and here it is in one statement only.
fn follows(goal: &str, premise: &str) -> bool {
    let options = "--rules owl2-rl --include-axioms --same-as expanded";
    let facts = Engine::facts(&options.split(' ').collect::<Vec<_>>(), premise);
    assert!(
        goal.lines().count() > 0 && goal.matches("_:").count() < 2,
        "{goal}"
    );
    goal.lines()
        .all(|statement| match statement.strip_prefix("_:") {
            Some(statement) => {
                let (_, rest) = statement.split_once(' ').unwrap();
                facts.iter().any(|fact| fact.ends_with(&format!(" {rest}")))
            }
            None => facts.contains(statement),
        })
}

/// Two members of a family with the same name are the same person. Somebody with that name who
/// is no member is not.
#[tokio::test]
async fn the_command_finds_what_follows_and_nothing_else() {
    let suite = W3c::open().unwrap();
    for (case, goal, expected) in [
        ("New-Feature-Keys-003", "conclusion-nt", true),
        ("New-Feature-Keys-004", "nonconclusion-nt", false),
    ] {
        let premise = document(&suite, case, "premise-nt").await;
        let goal = document(&suite, case, goal).await;
        assert!(!is_refuted(&premise), "{case}");
        assert_eq!(follows(&goal, &premise), expected, "{case}");
    }
}
#[tokio::test]
async fn the_command_finds_a_contradiction() {
    let suite = W3c::open().unwrap();
    let premise = document(&suite, "New-Feature-AsymmetricProperty-001", "premise-nt").await;
    assert!(is_refuted(&premise));
}

/// The cases in the table of a section of the documentation.
fn documented(section: &str) -> BTreeSet<&'static str> {
    let page = include_str!("../docs/owl2-rl.md");
    let heading = format!("### {section}");
    // By line, as Windows can have other line ends.
    let lines = page.lines().skip_while(|line| *line != heading).skip(1);
    let section = lines.take_while(|line| !line.starts_with('#'));
    let rows = section.filter(|line| line.starts_with("| `"));
    rows.map(|line| line.split('`').nth(1).unwrap()).collect()
}
#[test]
fn the_documentation_names_every_entailment_that_is_not_found() {
    let known = include_str!("owl2_conformance_support/known-failures.toml");
    let known = KnownFailures::from_toml(known).unwrap();
    let known: BTreeSet<_> = known.iter().map(|failure| failure.check.case()).collect();
    assert_eq!(documented("What the rules do not find"), known);
}
#[test]
fn the_documentation_names_every_check_that_is_wrong() {
    let suite = W3c::open().unwrap();
    let [profile, semantics] =
        ["owl2-rl", "owl2-rdf-based-semantics"].map(|name| name.parse::<ProfileToken>().unwrap());
    let cases = suite.suite().index().cases.iter();
    let wrong = cases.filter(|case| {
        case.checks.iter().any(|check| {
            check.kind() == CheckKind::Entails
                && !check.errata.is_empty()
                && check.profiles.contains(&profile)
                && check.semantics.contains(&semantics)
        })
    });
    let wrong: BTreeSet<_> = wrong.map(|case| case.id.as_str()).collect();
    assert_eq!(documented("Checks that are wrong"), wrong);
}
