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
const PASSING: [&str; 63] = [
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
    "eval-neg-01",
    "eval-neg-02a",
    "eval-neg-02b",
    "example-1",
    "example-2",
    "example-3",
    "example-5",
    "eval-filter-01",
    "eval-filter-error-1",
    "eval-assign-01",
    "eval-assign-02",
    "eval-assign-03",
    "eval-assign-error-1",
    "link-path-1",
    "link-path-2",
    "example-4",
    "eval-bnodes-01",
    "eval-bnodes-02",
    "eval-bnodes-03",
    "eval-group-01",
    "eval-group-02",
    "eval-group-03",
    "eval-group-04",
    "eval-group-05",
    "eval-group-06",
    "eval-group-07",
    "eval-group-08",
    "eval-group-09",
    "eval-group-10",
    "eval-group-11",
    "eval-group-12",
    "eval-group-13",
    "eval-group-14",
    "eval-group-15",
    "eval-group-16",
    "eval-group-17",
    "eval-group-18",
    "eval-group-19",
    "eval-group-20",
    "eval-group-22",
    "eval-group-23",
    "eval-group-24",
    "eval-group-25",
    "eval-group-26",
    "eval-group-27",
    "eval-group-28",
    "eval-group-29",
    "eval-group-30",
    "eval-group-31",
];
/// What the other tests wait for, in the order in which ADR 0023 adds it. The command names
/// the first part of a rule that it cannot run, which is not always all that is missing.
const WAITING: [(&str, &[(&str, &str)]); 1] = [(
    "GROUND",
    &[
        ("eval-neg-ground-01", "GROUND"),
        ("eval-neg-ground-02", "GROUND"),
        ("eval-neg-ground-03", "GROUND"),
        ("eval-neg-ground-04", "GROUND"),
        ("eval-neg-ground-05", "GROUND"),
        ("eval-neg-ground-06", "GROUND"),
        ("eval-where-ground-01", "GROUND"),
        ("eval-where-ground-02", "GROUND"),
        ("eval-where-ground-03", "GROUND"),
        ("eval-group-21", "GROUND"),
        ("eval-dft-value-01", "GROUND"),
        ("eval-dft-value-02", "GROUND"),
    ],
)];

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
