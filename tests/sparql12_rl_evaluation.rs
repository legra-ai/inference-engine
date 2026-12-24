//! The evaluation tests of the W3C SPARQL 1.2 RL test suite, through the command.
#![cfg(feature = "cli")]
use oxrdf::Graph;
use oxrdf::graph::CanonicalizationAlgorithm;
use oxttl::{NTriplesParser, TurtleParser};
use std::{collections::BTreeMap, process::Command};

mod sparql12_rl_suite;
use sparql12_rl_suite::{Case, cases, root};

impl Case {
    /// The triples that the command infers, or why it does not run.
    fn infer(&self, data: &str) -> Result<Graph, String> {
        let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .current_dir(root())
            .args(["--rules", &format!("./{}", self.rules)])
            .args(["--emit", "inferred", "--output-format", "nt"])
            .args(["--no-metadata", "-q", data])
            .output()
            .unwrap();
        if !output.status.success() {
            assert!(output.stdout.is_empty(), "{}", self.name);
            return Err(String::from_utf8(output.stderr).unwrap());
        }
        let triples = NTriplesParser::new().for_slice(&output.stdout);
        Ok(triples.map(Result::unwrap).collect())
    }
    fn outcome(&self) -> String {
        let [data, result] = self.graphs.as_ref().unwrap();
        let mut inferred = match self.infer(data) {
            Ok(inferred) => inferred,
            Err(error) => {
                let refusal = error
                    .trim_end()
                    .strip_suffix(" is not supported yet when rules run");
                let refusal = refusal.unwrap_or_else(|| panic!("{}: {error}", self.name));
                return refusal.rsplit(", ").next().unwrap().to_owned();
            }
        };
        let text = std::fs::read(root().join(result)).unwrap();
        let mut expected: Graph = TurtleParser::new()
            .for_slice(&text)
            .map(Result::unwrap)
            .collect();
        inferred.canonicalize(CanonicalizationAlgorithm::Unstable);
        expected.canonicalize(CanonicalizationAlgorithm::Unstable);
        if inferred == expected {
            "pass".to_owned()
        } else {
            format!("\ninferred {inferred}\nexpected {expected}")
        }
    }
}

/// The tests that pass.
const PASSING: [&str; 17] = [
    "eval-basic-01",
    "eval-basic-02",
    "eval-basic-bnodes-pattern-1",
    "eval-basic-bnodes-pattern-2",
    "eval-basic-bnodes-pattern-3",
    "eval-basic-bnodes-pattern-4",
    "eval-data-01",
    "eval-data-02",
    "eval-rdfs-subclass-1",
    "eval-rdfs-subproperty-1",
    "eval-rdfs-domain-1",
    "eval-rdfs-domain-2",
    "eval-rdfs-range-1",
    "eval-rdfs-range-2",
    "example-1",
    "example-2",
    "example-3",
];
/// What the other tests wait for, in the order in which ADR 0023 adds it. The command names
/// the first part of a rule that it cannot run, which is not always all that is missing.
const WAITING: [(&str, &[(&str, &str)]); 5] = [
    (
        "negation",
        &[
            ("eval-neg-01", "NOT"),
            ("eval-neg-02a", "NOT"),
            ("eval-neg-02b", "NOT"),
            ("example-5", "NOT"),
        ],
    ),
    (
        "FILTER and SET",
        &[
            ("eval-filter-01", "FILTER"),
            ("eval-filter-error-1", "FILTER"),
            ("eval-assign-01", "SET"),
            ("eval-assign-02", "SET"),
            ("eval-assign-03", "SET"),
            ("eval-assign-error-1", "SET"),
            ("link-path-1", "FILTER"),
            ("link-path-2", "FILTER"),
            ("example-4", "FILTER"),
        ],
    ),
    (
        "rules that run once and new terms",
        &[
            ("eval-bnodes-01", "a blank node in the head"),
            ("eval-bnodes-02", "a blank node in the head"),
            ("eval-bnodes-03", "a blank node in the head"),
        ],
    ),
    (
        "aggregates",
        &[
            ("eval-group-01", "GROUP"),
            ("eval-group-02", "GROUP"),
            ("eval-group-03", "GROUP"),
            ("eval-group-04", "GROUP"),
            ("eval-group-05", "GROUP"),
            ("eval-group-06", "GROUP"),
            ("eval-group-07", "GROUP"),
            ("eval-group-08", "GROUP"),
            ("eval-group-09", "GROUP"),
            ("eval-group-10", "GROUP"),
            ("eval-group-11", "GROUP"),
            ("eval-group-12", "GROUP"),
            ("eval-group-13", "GROUP"),
            ("eval-group-14", "GROUP"),
            ("eval-group-15", "GROUP"),
            ("eval-group-16", "GROUP"),
            ("eval-group-17", "GROUP"),
            ("eval-group-18", "GROUP"),
            ("eval-group-19", "GROUP"),
            ("eval-group-20", "GROUP"),
            ("eval-group-22", "GROUP"),
            ("eval-group-23", "GROUP"),
            ("eval-group-24", "GROUP"),
            ("eval-group-25", "GROUP"),
            ("eval-group-26", "GROUP"),
            ("eval-group-27", "GROUP"),
            ("eval-group-28", "GROUP"),
            ("eval-group-29", "GROUP"),
            ("eval-group-30", "GROUP"),
            ("eval-group-31", "GROUP"),
        ],
    ),
    (
        "GROUND",
        &[
            ("eval-neg-ground-01", "NOT"),
            ("eval-neg-ground-02", "NOT"),
            ("eval-neg-ground-03", "NOT"),
            ("eval-neg-ground-04", "NOT"),
            ("eval-neg-ground-05", "NOT"),
            ("eval-neg-ground-06", "NOT"),
            ("eval-where-ground-01", "GROUND"),
            ("eval-where-ground-02", "GROUND"),
            ("eval-where-ground-03", "GROUND"),
            ("eval-group-21", "GROUND"),
            ("eval-dft-value-01", "NOT"),
            ("eval-dft-value-02", "GROUND"),
        ],
    ),
];

/// Fails if a test starts or stops to pass, or if another reason keeps it from running.
#[test]
fn each_evaluation_test_passes_or_waits_for_a_known_part() {
    let passing = PASSING.map(|name| (name.to_owned(), "pass".to_owned()));
    let waiting = WAITING.iter().flat_map(|(_, tests)| *tests);
    let waiting = waiting.map(|(name, part)| ((*name).to_owned(), (*part).to_owned()));
    let expected: BTreeMap<_, _> = passing.into_iter().chain(waiting).collect();
    let cases = ["eval", "eval2", "examples"].into_iter().flat_map(cases);
    let found: BTreeMap<_, _> = cases
        .map(|case| {
            let name = case.name.rsplit('/').next().unwrap();
            (name.to_owned(), case.outcome())
        })
        .collect();
    assert_eq!(found.len(), 75);
    assert_eq!(found, expected);
}
