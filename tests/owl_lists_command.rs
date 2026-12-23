//! The command with the rules of OWL 2 RL that read a list.
#![cfg(feature = "cli")]
mod list_support;
mod naive;
mod nemo_support;
mod owl_support;
mod same_as_support;
use list_support::{list, program, with_intersections, with_lists};
use naive::Naive;
use owl_support::{Graph, Numbers};
use same_as_support::{Names, OPTIONS, command, found};
use std::{collections::BTreeSet, process::Output};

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
        let relational = "rdfs-core,owl-relational,owl-lists";
        let equality = "owl-relational,owl-equality,owl-lists";
        for (rules, equal, make) in [
            (relational, false, with_lists as fn(_, _, _) -> _),
            (equality, true, with_lists),
            (relational, false, with_intersections),
            (equality, true, with_intersections),
        ]
        .into_iter()
        // The larger graphs take most of the time.
        .take(if seed % 3 == 0 { 4 } else { 2 })
        {
            let graph = make(seed, 24, equal);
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

/// Classes with a few or with hundreds of members, in lists that need several rounds. Some
/// lists have more members than a rule that is applied for new facts of each premise.
#[test]
fn many_intersections_have_the_members_of_a_plain_evaluation() {
    const CLASSES: u64 = 40;
    const THINGS: u64 = 500;
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.nt");
    for seed in 0..2 {
        let mut graph = Graph::default();
        let mut numbers = Numbers(seed);
        // The members of each class.
        let mut members = vec![BTreeSet::new(); CLASSES as usize];
        for class in 0..CLASSES {
            for thing in 0..THINGS {
                if numbers.below(1 + class % 12) == 0 {
                    members[class as usize].insert(thing);
                    let [thing, class] = [format!("urn:x{thing}"), format!("urn:c{class}")];
                    graph.add(&thing, "rdf:type", &class);
                }
            }
        }
        let equal: Vec<_> = (0..20).map(|i| [i * 7, 400 + i]).collect();
        for pair in &equal {
            let [a, b] = pair.map(|thing| format!("urn:x{thing}"));
            graph.add(&a, "owl:sameAs", &b);
        }
        let mut lists = Vec::new();
        for number in 0..60 {
            let length = 1 + numbers.below(if number % 10 == 0 { 24 } else { 4 });
            let of: Vec<_> = (0..length).map(|_| numbers.below(CLASSES)).collect();
            let names: Vec<_> = of.iter().map(|class| format!("urn:c{class}")).collect();
            let head = list(&mut graph, &format!("urn:l{number}"), &names);
            let class = numbers.below(CLASSES);
            graph.add(&format!("urn:c{class}"), "owl:intersectionOf", &head);
            lists.push((class as usize, of));
        }
        std::fs::write(&input, graph.n_triples()).unwrap();
        let count = |members: &[BTreeSet<u64>]| members.iter().map(BTreeSet::len).sum::<usize>();
        let mut before = 0;
        while before < count(&members) {
            before = count(&members);
            for (class, of) in &lists {
                let mut all = members[of[0] as usize].clone();
                all.retain(|thing| of.iter().all(|c| members[*c as usize].contains(thing)));
                members[*class].extend(all);
                let all = members[*class].clone();
                for class in of {
                    members[*class as usize].extend(&all);
                }
            }
            for members in &mut members {
                for pair in &equal {
                    if pair.iter().any(|thing| members.contains(thing)) {
                        members.extend(pair);
                    }
                }
            }
        }
        for workers in OPTIONS {
            let rules = ["--rules", "owl-relational,owl-equality,owl-lists"];
            let options = [&rules, workers, &["--same-as", "expanded"]].concat();
            let output = command(&input, &options);
            assert!(output.status.success(), "{}", errors(&output));
            let mut found = vec![BTreeSet::new(); CLASSES as usize];
            for line in std::str::from_utf8(&output.stdout).unwrap().lines() {
                let mut terms = line.split(' ');
                let mut number = |kind: &str| {
                    let term = terms.next()?.strip_prefix("<urn:")?.strip_suffix('>')?;
                    term.strip_prefix(kind)?.parse::<u64>().ok()
                };
                if let (Some(thing), None, Some(class)) = (number("x"), number(""), number("c")) {
                    assert!(found[class as usize].insert(thing), "{line} is there twice");
                }
            }
            assert!(found == members, "seed {seed} {options:?}");
        }
    }
}

/// A conclusion that a run reviews needs its premises, so it comes from a rule of its own.
#[test]
fn an_intersection_that_is_a_datatype_gives_findings() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.ttl");
    let text = r#"@prefix owl: <http://www.w3.org/2002/07/owl#> .
        @prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
        @prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
        <urn:p> rdfs:range <urn:a> .
        <urn:x> <urn:p> "abc" .
        xsd:integer owl:intersectionOf ( <urn:a> ) ."#;
    std::fs::write(&input, text).unwrap();
    let output = command(&input, &["--rules", "rdfs,owl-lists"]);
    assert!(output.status.success(), "{output:?}");
    let errors = errors(&output);
    assert!(
        errors.contains("1 literals outside a datatype required of them"),
        "{errors}"
    );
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

#[test]
fn the_default_has_the_rules_about_lists() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.ttl");
    let text = "@prefix owl: <http://www.w3.org/2002/07/owl#> .
        <urn:grandparent> owl:propertyChainAxiom ( <urn:parent> <urn:parent> ) .
        <urn:Mother> owl:intersectionOf ( <urn:Parent> <urn:Woman> ) .
        <urn:Parent> owl:unionOf ( <urn:Mother> <urn:Father> ) .
        <urn:Primary> owl:oneOf ( <urn:red> ) .
        <urn:a> <urn:parent> <urn:b> . <urn:b> <urn:parent> <urn:c> .
        <urn:b> a <urn:Parent>, <urn:Woman> . <urn:d> a <urn:Father> .";
    std::fs::write(&input, text).unwrap();
    let output = command(&input, &[]);
    assert!(output.status.success(), "{output:?}");
    let text = std::str::from_utf8(&output.stdout).unwrap();
    let is_a = "<http://www.w3.org/1999/02/22-rdf-syntax-ns#type>";
    for fact in [
        "<urn:a> <urn:grandparent> <urn:c> .".to_owned(),
        format!("<urn:b> {is_a} <urn:Mother> ."),
        format!("<urn:d> {is_a} <urn:Parent> ."),
        format!("<urn:red> {is_a} <urn:Primary> ."),
    ] {
        assert!(text.lines().any(|line| line == fact), "{fact}");
    }
}
