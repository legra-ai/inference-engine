//! What the engine does with the texts of the W3C tests for SPARQL 1.2 RL, whatever they test.
//!
//! `sparql12_rl_conformance.rs` runs the tests themselves.
use inference_engine::sparql_rl::{ParseOptions, RuleLimits, RuleSet};
use sparql_conformance::{SparqlSuite, conformance_core::index::CheckKind};
use std::collections::BTreeMap;
use tokio::io::AsyncReadExt;

/// A file in the W3C suite that no manifest names, so it is in no case.
const WITHOUT_A_CASE: &str = "PREFIX : <http://example/>
RULE { ?x :connected ?z }
WHERE {
     ?x :link ?z {| :weight ?w |}
     FILTER(?w > 5)
}
RULE { ?x :connected ?y }
WHERE {
    ?x :connected ?z . ?z :connected ?y
}
";

/// Each file with rules, and whether an evaluation test has it.
async fn texts() -> BTreeMap<String, (String, bool)> {
    let suite = SparqlSuite::w3c_sparql12_rl().unwrap();
    let mut texts = BTreeMap::new();
    for case in &suite.suite().index().cases {
        let is_evaluated = case
            .checks
            .iter()
            .any(|check| check.kind() == CheckKind::Derive);
        let documents = case.documents.iter();
        for document in documents.filter(|known| known.path.as_str().ends_with(".srl")) {
            let mut text = String::new();
            let mut reader = suite.suite().open(document).await.unwrap();
            reader.read_to_string(&mut text).await.unwrap();
            let entry = texts.entry(document.path.as_str().to_owned());
            entry.or_insert((text, false)).1 |= is_evaluated;
        }
    }
    texts
}

#[tokio::test]
async fn the_rules_of_evaluation_tests_are_translated() {
    let limits = RuleLimits::standard();
    let mut texts = texts().await;
    texts.retain(|_, (_, is_evaluated)| *is_evaluated);
    assert_eq!(texts.len(), 69);
    texts.insert(
        "link-2-path.srl".to_owned(),
        (WITHOUT_A_CASE.to_owned(), true),
    );
    for (name, (text, _)) in texts {
        let options = ParseOptions {
            base: Some("https://example.org/rules".parse().unwrap()),
            ..ParseOptions::default()
        };
        let rules = RuleSet::parse(&text, &options, &limits);
        let rules = rules.unwrap_or_else(|error| panic!("{name}: {error}"));
        let checked = rules.check(&limits);
        let checked = checked.unwrap_or_else(|error| panic!("{name}: {error}"));
        let lowered = checked.lower(&limits);
        lowered.unwrap_or_else(|error| panic!("{name}: {error}"));
    }
}

/// Whatever is left of a rule set after a cut or a lost character, the outcome is a rule
/// set or an error, and never a panic.
#[tokio::test]
async fn damaged_rules_never_panic() {
    let limits = RuleLimits::standard();
    let read = |text: &str| {
        if let Ok(rules) = RuleSet::parse(text, &ParseOptions::default(), &limits)
            && let Ok(checked) = rules.check(&limits)
        {
            let _ = checked.lower(&limits);
        }
    };
    let texts = texts().await;
    assert!(texts.len() > 380, "{}", texts.len());
    for (text, _) in texts.values() {
        for (at, character) in text.char_indices() {
            read(&text[..at]);
            read(&[&text[..at], &text[at + character.len_utf8()..]].concat());
        }
    }
}
