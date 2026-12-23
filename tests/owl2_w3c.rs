//! The approved W3C test cases of OWL 2 that have profile RL and the RDF-based semantics.
//!
//! The cases ask what the semantics entails. The rules of OWL 2 RL derive less: the standard
//! promises all that follows only for some facts about individuals (theorem PR1). So there
//! are entailments that no rule derives, listed here with the reason.
#![cfg(feature = "cli")]
mod owl2_w3c_support;
use owl2_w3c_support::{Check, Corpus, Engine};
use std::{
    collections::{BTreeMap, BTreeSet},
    thread,
};

const NO_DIFFERENCE: &str = "Only dt-diff concludes owl:differentFrom, and only of literals.";
const NO_LIST: &str = "No rule makes a list, so none concludes a new owl:AllDifferent.";
const NO_COMPLEMENT: &str = "No rule concludes owl:complementOf.";
const NO_NEW_CLASS: &str = "No rule makes a class that the premise does not have.";
const NO_RANGE_OF_VALUES: &str =
    "No rule compares the values of two datatypes, so none concludes a range from them.";
const NO_REFLEXIVITY: &str = "No rule reads owl:ReflexiveProperty: it is not in the profile.";
const NO_TRANSITIVITY: &str = "No rule concludes owl:TransitiveProperty.";

/// Entailments of the semantics that no rule of OWL 2 RL has.
const NOT_DERIVED: [(&str, &str); 16] = [
    ("DisjointClasses-001", NO_COMPLEMENT),
    ("DisjointClasses-003", NO_COMPLEMENT),
    ("New-Feature-DisjointDataProperties-002", NO_LIST),
    ("New-Feature-DisjointObjectProperties-001", NO_DIFFERENCE),
    ("New-Feature-DisjointObjectProperties-002", NO_LIST),
    ("New-Feature-ObjectQCR-002", NO_COMPLEMENT),
    ("New-Feature-ReflexiveProperty-001", NO_REFLEXIVITY),
    ("WebOnt-I5.26-010", NO_NEW_CLASS),
    ("WebOnt-I5.5-005", NO_NEW_CLASS),
    ("WebOnt-I5.8-006", NO_RANGE_OF_VALUES),
    ("WebOnt-I5.8-008", NO_RANGE_OF_VALUES),
    ("WebOnt-I5.8-009", NO_RANGE_OF_VALUES),
    ("WebOnt-differentFrom-001", NO_DIFFERENCE),
    ("chain2trans1", NO_TRANSITIVITY),
    ("owl2-rl-rules-fp-differentFrom", NO_DIFFERENCE),
    ("owl2-rl-rules-ifp-differentFrom", NO_DIFFERENCE),
];

#[test]
fn the_files_are_those_of_w3c() {
    let corpus = Corpus::new();
    corpus.verify();
    assert_eq!(corpus.cases.len(), 68);
}

/// All checks pass but for the entailments that no rule has. If one of these starts to pass,
/// this fails as well.
#[test]
fn the_cases_have_the_known_results() {
    let corpus = Corpus::new();
    let premises: Vec<_> = corpus.cases.iter().map(|case| case.premise()).collect();
    let mut refuted = Vec::new();
    for some in premises.chunks(4) {
        refuted.extend(thread::scope(|scope| {
            // bounded: four processes at a time.
            let runs: Vec<_> = some
                .iter()
                .map(|premise| scope.spawn(move || Engine::refutes(premise)))
                .collect();
            let results = runs.into_iter().map(|run| run.join().unwrap());
            results.collect::<Vec<_>>()
        }));
    }
    let closure = Engine::closure(&premises.concat());
    let mut passed = BTreeMap::<Check, usize>::new();
    let mut failed = BTreeSet::new();
    for (case, is_refuted) in corpus.cases.iter().zip(refuted) {
        for check in &case.checks {
            // Everything follows from a contradiction.
            let follows = || is_refuted || case.goal(*check).unwrap().follows_from(&closure);
            let passes = match check {
                Check::Consistent => !is_refuted,
                Check::Inconsistent => is_refuted,
                Check::Entails => follows(),
                Check::EntailsNot => !follows(),
            };
            if passes {
                *passed.entry(*check).or_default() += 1;
            } else {
                failed.insert((case.name.as_str(), *check));
            }
        }
    }
    let known = NOT_DERIVED.iter().map(|(name, _)| (*name, Check::Entails));
    assert_eq!(failed, known.collect());
    let expected = [
        (Check::Consistent, 54),
        (Check::Inconsistent, 14),
        (Check::Entails, 10),
        (Check::EntailsNot, 4),
    ];
    assert_eq!(passed, expected.into());
}

/// The documentation has the same list.
#[test]
fn the_documentation_names_every_entailment_that_is_not_derived() {
    let page = include_str!("../docs/owl2-rl.md");
    let (_, section) = page.split_once("\n## W3C test cases\n").unwrap();
    let (_, section) = section.split_once("| Case |").unwrap();
    let rows = section.lines().filter(|line| line.starts_with("| `"));
    let named: BTreeSet<_> = rows.map(|line| line.split('`').nth(1).unwrap()).collect();
    assert_eq!(named, NOT_DERIVED.iter().map(|(name, _)| *name).collect());
}
