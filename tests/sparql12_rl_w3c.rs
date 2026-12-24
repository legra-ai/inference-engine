//! The W3C SPARQL 1.2 RL test suite, as far as it is about reading and checking rules.
//!
//! Every entry of every manifest is accounted for: syntax, well-formedness and
//! stratification tests run, and the rule files of evaluation tests are read, checked
//! and translated. `sparql12_rl_evaluation.rs` runs the evaluation tests.

use inference_engine::sparql_rl::{CheckError, ParseOptions, RuleLimits, RuleSet};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

mod sparql12_rl_suite;
use sparql12_rl_suite::{Case, cases, root};

/// Run the cases of a group and return how many of each kind there are.
fn run(group: &str, outcome: impl Fn(&Case) -> Result<(), String>) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    let mut failures = Vec::new();
    for case in cases(group) {
        if let Err(problem) = outcome(&case) {
            failures.push(format!("{} ({}): {problem}", case.name, case.rules));
        }
        *counts.entry(case.kind).or_insert(0) += 1;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    counts
}
fn counts<const N: usize>(expected: [(&str, usize); N]) -> BTreeMap<String, usize> {
    expected
        .map(|(kind, count)| (kind.to_owned(), count))
        .into()
}

#[test]
fn the_suite_is_the_pinned_one() {
    let provenance = std::fs::read(root().join("provenance.json")).unwrap();
    let provenance: serde_json::Value = serde_json::from_slice(&provenance).unwrap();
    let files = provenance["files"].as_object().unwrap();
    let mut found = BTreeSet::new();
    for entry in std::fs::read_dir(root()).unwrap() {
        let path = entry.unwrap().path();
        let inside = path.is_dir().then(|| std::fs::read_dir(&path).unwrap());
        let inside = inside
            .into_iter()
            .flatten()
            .map(|file| file.unwrap().path());
        for file in inside.chain([path.clone()]) {
            if file
                .extension()
                .is_some_and(|kind| kind == "srl" || kind == "ttl")
            {
                let name = file.strip_prefix(root()).unwrap().to_str().unwrap();
                found.insert(name.replace('\\', "/"));
            }
        }
    }
    assert_eq!(found, files.keys().cloned().collect());
    for (name, expected) in files {
        let hash = Sha256::digest(std::fs::read(root().join(name)).unwrap());
        let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(expected.as_str(), Some(hash.as_str()), "{name}");
    }
}

#[test]
fn syntax() {
    let run = run("syntax", |case| match (case.kind.as_str(), case.parse()) {
        ("RulesPositiveSyntaxTest", Err(error)) => Err(error),
        ("RulesNegativeSyntaxTest", Ok(_)) => Err("accepted".to_owned()),
        _ => Ok(()),
    });
    assert_eq!(
        run,
        counts([
            ("RulesPositiveSyntaxTest", 146),
            ("RulesNegativeSyntaxTest", 66)
        ])
    );
}

#[test]
fn well_formedness() {
    let run = run("wellformed", |case| {
        let rules = case.parse()?;
        match (case.kind.as_str(), rules.check_well_formed()) {
            ("RulesPositiveWellFormednessTest", Err(error)) => Err(error.to_string()),
            ("RulesNegativeWellFormednessTest", Ok(())) => Err("accepted".to_owned()),
            _ => Ok(()),
        }
    });
    assert_eq!(
        run,
        counts([
            ("RulesPositiveWellFormednessTest", 40),
            ("RulesNegativeWellFormednessTest", 46)
        ])
    );
}

#[test]
fn stratification() {
    let run = run("stratification", |case| {
        match (case.kind.as_str(), case.check()) {
            ("RulesPositiveStratificationTest", Ok(()))
            | ("RulesNegativeStratificationTest", Err(CheckError::Unstratifiable(_))) => Ok(()),
            (_, outcome) => Err(format!("{outcome:?}")),
        }
    });
    assert_eq!(
        run,
        counts([
            ("RulesPositiveStratificationTest", 11),
            ("RulesNegativeStratificationTest", 10)
        ])
    );
}

#[test]
fn rules_of_evaluation_tests_are_read_checked_and_translated() {
    let mut problems = Vec::new();
    let mut all = 0;
    for (group, expected) in [("eval", 66), ("eval2", 4), ("examples", 5)] {
        let cases = cases(group);
        assert_eq!(cases.len(), expected, "{group}");
        let mut files: BTreeSet<_> = cases.into_iter().map(|case| case.rules).collect();
        // One file of the suite is in no manifest.
        for file in std::fs::read_dir(root().join(group)).unwrap() {
            let name = file.unwrap().file_name().into_string().unwrap();
            if name.ends_with(".srl") {
                files.insert(format!("{group}/{name}"));
            }
        }
        all += files.len();
        for rules in files {
            let case = Case {
                name: rules.clone(),
                kind: String::new(),
                rules,
                graphs: None,
            };
            let limits = RuleLimits::standard();
            let checked = case
                .parse()
                .and_then(|rules| rules.check(&limits).map_err(|error| error.to_string()));
            let lowered = checked
                .and_then(|checked| checked.lower(&limits).map_err(|error| error.to_string()));
            if let Err(error) = lowered {
                problems.push(format!("{}: {error}", case.rules));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert_eq!(all, 70);
}

/// Whatever is left of a rule set after a cut or a lost character, the outcome is a rule
/// set or an error, and never a panic.
#[test]
fn damaged_rules_never_panic() {
    let limits = RuleLimits::standard();
    let read = |text: &str| {
        if let Ok(rules) = RuleSet::parse(text, &ParseOptions::default(), &limits)
            && let Ok(checked) = rules.check(&limits)
        {
            let _ = checked.lower(&limits);
        }
    };
    for group in [
        "syntax",
        "wellformed",
        "stratification",
        "eval",
        "eval2",
        "examples",
    ] {
        for case in cases(group) {
            let text = case.text();
            for (at, character) in text.char_indices() {
                read(&text[..at]);
                read(&[&text[..at], &text[at + character.len_utf8()..]].concat());
            }
        }
    }
}
