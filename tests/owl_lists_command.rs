//! The command with the rules of OWL 2 RL that read a list.
#![cfg(feature = "cli")]
mod list_support;
mod naive;
mod nemo_support;
mod owl_support;
mod same_as_support;
use list_support::{list, program, with_lists};
use naive::Naive;
use owl_support::Graph;
use same_as_support::{Names, OPTIONS, command, found};
use std::process::Output;

fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}

#[test]
fn random_graphs_have_the_facts_of_the_plain_rules() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.nt");
    let seeds = std::env::var("IE_SEEDS").map_or(30, |seeds| seeds.parse().unwrap());
    let mut compared = 0;
    for seed in 0..seeds {
        for (rules, equal) in [
            ("rdfs-core,owl-relational,owl-lists", false),
            ("owl-relational,owl-equality,owl-lists", true),
        ] {
            let graph = with_lists(seed, 24, equal);
            let blocks = rules.split(',').map(|name| name.parse().unwrap()).collect();
            let program = program(&blocks);
            let mut names = Names::default();
            let facts = graph
                .0
                .iter()
                .map(|row| row.each_ref().map(|t| names.iri(t)));
            let facts = facts.collect();
            let expected = Naive::new(&program, |iri| names.iri(iri)).close(&facts);
            if expected.len() > 700 {
                continue;
            }
            std::fs::write(&input, graph.n_triples()).unwrap();
            for workers in OPTIONS {
                let mut options = [&["--rules", rules], workers].concat();
                if equal {
                    options.extend(["--same-as", "expanded"]);
                }
                let output = command(&input, &options);
                assert!(output.status.success(), "{output:?}");
                assert!(!errors(&output).contains("malformed"), "{output:?}");
                let all = found(&output.stdout, &mut names);
                assert_eq!(all, expected, "seed {seed} {options:?}");
            }
            compared += 1;
        }
    }
    assert!(compared > seeds, "{compared}");
}

/// The same with Nemo, an engine that shares no code with this one. `IE_NEMO` names it.
#[test]
fn random_graphs_agree_with_nemo() {
    let Some(nemo) = nemo_support::Nemo::installed() else {
        return;
    };
    let rules = "rdfs-core,owl-relational,owl-lists";
    let blocks = rules.split(',').map(|name| name.parse().unwrap()).collect();
    let program = program(&blocks);
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.nt");
    for seed in 2000..2012 {
        std::fs::write(&input, with_lists(seed, 40, false).n_triples()).unwrap();
        let mut names = Names::default();
        let expected = found(nemo.close(&program, &input, &[]).as_bytes(), &mut names);
        let output = command(&input, &["--rules", rules]);
        assert_eq!(found(&output.stdout, &mut names), expected, "seed {seed}");
    }
}

/// Every property of a chain multiplies the matches, and every class of an intersection
/// tests them. Neither may use up the stack of a thread.
#[test]
fn long_lists_work() {
    /// More than the matches that a worker keeps together.
    const LANES: usize = 1500;
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.nt");
    let mut graph = Graph::default();
    let classes: Vec<_> = (0..2000).map(|i| format!("urn:c{i}")).collect();
    let head = list(&mut graph, "urn:l", &classes);
    graph.add("urn:all", "owl:intersectionOf", &head);
    for class in &classes {
        graph.add("urn:x", "rdf:type", class);
    }
    graph.add("urn:y", "rdf:type", "urn:c0");
    // Each step doubles the matches, and the next one loses half of them again.
    let steps: Vec<_> = (0..32).map(|i| format!("urn:p{i}")).collect();
    let head = list(&mut graph, "urn:k", &steps);
    graph.add("urn:chain", "owl:propertyChainAxiom", &head);
    for (i, step) in steps.iter().enumerate() {
        for lane in 0..LANES {
            let from = format!("urn:n{i}-{lane}");
            graph.add(&from, step, &format!("urn:n{}-{lane}", i + 1));
            graph.add(&from, step, &format!("urn:end{i}-{lane}"));
        }
    }
    let longer: Vec<_> = (0..33).map(|i| format!("urn:p{i}")).collect();
    let head = list(&mut graph, "urn:j", &longer);
    graph.add("urn:longer", "owl:propertyChainAxiom", &head);
    std::fs::write(&input, graph.n_triples()).unwrap();
    let output = command(&input, &["--rules", "owl-lists"]);
    assert!(output.status.success(), "{}", errors(&output));
    let text = std::str::from_utf8(&output.stdout).unwrap();
    let ends = text.lines().filter(|line| line.contains("> <urn:chain> <"));
    // The last step has two values for each lane.
    assert_eq!(ends.count(), 2 * LANES);
    assert!(text.contains("<urn:n0-7> <urn:chain> <urn:n32-7> ."));
    assert!(errors(&output).contains("more than 32 properties"));
    assert!(
        text.lines()
            .any(|l| l.starts_with("<urn:x>") && l.ends_with("<urn:all> ."))
    );
    assert!(
        !text
            .lines()
            .any(|l| l.starts_with("<urn:y>") && l.ends_with("<urn:all> ."))
    );
}

#[test]
fn a_malformed_list_gives_a_notice_and_a_strict_run_fails() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.nt");
    let mut graph = Graph::default();
    for i in 0..5 {
        let (class, cell) = (format!("urn:c{i}"), format!("urn:l{i}"));
        graph.add(&class, "owl:unionOf", &cell);
        graph.add(&cell, "rdf:first", "urn:a");
    }
    std::fs::write(&input, graph.n_triples()).unwrap();
    for rules in ["owl-lists", "rdfs,owl-equality,owl-lists"] {
        for workers in ["1", "16"] {
            let output = command(&input, &["--rules", rules, "--workers", workers]);
            assert!(output.status.success(), "{output:?}");
            let errors = errors(&output);
            assert!(
                errors.contains("5 OWL lists are malformed and were not used"),
                "{errors}"
            );
            assert!(
                errors.contains("urn:c0") && errors.contains("urn:c2"),
                "{errors}"
            );
            assert!(
                errors.contains("and 2 more") && !errors.contains("urn:c3"),
                "{errors}"
            );
        }
    }
    let quiet = command(&input, &["--rules", "owl-lists", "--quiet"]);
    assert_eq!(errors(&quiet), "");
    let strict = command(&input, &["--rules", "rdfs,owl-lists", "--strict"]);
    assert!(!strict.status.success());
    assert!(errors(&strict).contains("malformed list"), "{strict:?}");
}
