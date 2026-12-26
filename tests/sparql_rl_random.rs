//! Random rules through the command, against an evaluation that tries every match.
#![cfg(feature = "cli")]
use std::collections::{BTreeMap, BTreeSet};

mod sparql_rl_command_support;
mod sparql_rl_naive;
use sparql_rl_command_support::{PREFIXES, Scene};
use sparql_rl_naive::{Choices, Facts, Part, Rule, Term, Triple, read};

#[test]
fn random_rules_match_a_naive_evaluation() {
    compare(20_261_224, 40, |choices| {
        vec![(0..=choices.below(4)).map(|_| choices.rule()).collect()]
    });
}

/// Rules in up to three layers, of which each `NOT` reads earlier ones.
#[test]
fn random_rules_with_not_match_a_naive_evaluation() {
    compare(20_261_225, 40, |choices| {
        let mut layers: Vec<Vec<_>> = vec![(0..choices.below(3)).map(|_| choices.rule()).collect()];
        for layer in 1..=1 + choices.below(3) {
            let rules = 1 + choices.below(2);
            layers.push((0..rules).map(|_| choices.layered_rule(layer)).collect());
        }
        layers
    });
}

/// Compare the results for random data and rules. The rules come in layers, which are
/// complete one after the other.
fn compare(seed: u64, rounds: usize, rules: impl Fn(&mut Choices) -> Vec<Vec<Rule>>) {
    let rounds = Choices::rounds(rounds);
    let mut choices = Choices(seed);
    let mut productive = 0;
    for round in 0..rounds {
        let data: Facts = (0..24)
            .map(|_| choices.triple(0, &mut Choices::name))
            .collect();
        let layers = rules(&mut choices);
        let equal: Vec<_> = (0..choices.below(3))
            .map(|_| [choices.name(), choices.name()])
            .collect();
        let mut lines: Vec<_> = data.iter().map(|fact| Term::texts(fact) + " .\n").collect();
        for [a, b] in &equal {
            lines.push(format!("{} owl:sameAs {} .\n", a.text(), b.text()));
        }
        let scene = Scene::new(&[("d.ttl", &lines.concat())]);
        for place in (1..lines.len()).rev() {
            lines.swap(place, choices.below(place as u64 + 1) as usize);
        }
        scene.write("shuffled.ttl", &format!("{PREFIXES}{}", lines.concat()));
        // The order of the rules in the text says nothing about the layers.
        let text: String = layers.iter().rev().flatten().map(Rule::text).collect();
        scene.write("r.srl", &format!("{PREFIXES}{text}"));

        let mut expected = data.clone();
        for rules in &layers {
            Rule::fixpoint(rules, &mut expected);
        }
        productive += usize::from(expected.len() > data.len());
        let without = |facts: &BTreeSet<String>| {
            let facts = facts.iter().filter(|fact| !fact.contains("owl:sameAs"));
            read(&facts.cloned().collect())
        };
        let plain = scene.facts(&["--rules", "r.srl", "d.ttl"]);
        assert_eq!(without(&plain), expected, "round {round}: {text}");
        let small = ["--max-memory", "1", "--rules", "r.srl", "shuffled.ttl"];
        assert_eq!(scene.facts(&small), plain, "round {round}: {text}");

        // With equal names, the facts are those of the smallest name of each class.
        let names = (0..6).map(|name| Term::Name(format!("n{name}")));
        let mut smallest: BTreeMap<_, _> = names.map(|name| (name.clone(), name)).collect();
        for _ in 0..6 {
            for [a, b] in &equal {
                let least = smallest[a].clone().min(smallest[b].clone());
                smallest.insert(a.clone(), least.clone());
                smallest.insert(b.clone(), least);
            }
        }
        let in_classes = |triple: &Triple| {
            let name = |term: &Term| smallest.get(term).unwrap_or(term).clone();
            triple.each_ref().map(|term| term.with(&name))
        };
        let merged = |facts: &Facts| -> Facts { facts.iter().map(&in_classes).collect() };
        let mut expected = merged(&data);
        for rules in &layers {
            let own: Vec<_> = rules.iter().map(|rule| rule.map(in_classes)).collect();
            Rule::fixpoint(&own, &mut expected);
        }
        for input in ["d.ttl", "shuffled.ttl"] {
            let found = scene.facts(&["--rules", "owl-equality,r.srl", input]);
            assert_eq!(
                merged(&without(&found)),
                expected,
                "round {round}: {text}{equal:?}"
            );
        }
    }
    assert!(
        productive * 8 >= rounds * 5,
        "only {productive} rule sets derive something"
    );
}

/// Rules with `NOT` together with a named rule that can make a `NOT` wrong. A run that ends
/// well has a result that follows from itself. Another one says so, and leaves the rules out.
#[test]
fn random_rules_with_not_and_named_rules_have_a_right_result_or_none() {
    let rounds = Choices::rounds(40);
    let mut choices = Choices(20_261_226);
    let mut ended = [0; 2];
    let layer = |layer: u64| Term::Name(format!("layer{layer}"));
    for round in 0..rounds {
        let data: Facts = (0..24)
            .map(|_| choices.triple(0, &mut Choices::name))
            .collect();
        // What a layer concludes can so be a fact of an earlier one.
        let upper = |choices: &mut Choices| match choices.below(4) {
            0 => Term::Name("p".to_owned()),
            1 => Term::Name("q".to_owned()),
            number => layer(number - 1),
        };
        let inclusions: Vec<_> = (0..=choices.below(2))
            .map(|_| [layer(1 + choices.below(3)), upper(&mut choices)])
            .collect();
        let mut rules: Vec<_> = (2..8)
            .map(|number| choices.layered_rule(number / 2))
            .collect();
        let text: String = rules.iter().map(Rule::text).collect();
        let mut lines: String = data.iter().map(|fact| Term::texts(fact) + " .\n").collect();
        for [lower, upper] in &inclusions {
            let (lower, upper) = (lower.text(), upper.text());
            lines.push_str(&format!("{lower} rdfs:subPropertyOf {upper} .\n"));
        }
        let scene = Scene::new(&[("d.ttl", &lines), ("r.srl", &text)]);
        // What rdfs7 and rdfs5 say of these properties, for the evaluation of the test.
        let variable = |name: &str| Term::Variable(name.to_owned());
        for [lower, upper] in inclusions {
            rules.push(Rule {
                head: [variable("s"), upper, variable("o")],
                body: vec![Part::Match([variable("s"), lower, variable("o")])],
            });
        }
        let arguments = ["--rules", "rdfs-core,r.srl", "--no-metadata", "-q", "d.ttl"];
        let output = scene.run(&arguments);
        ended[usize::from(output.status.success())] += 1;
        if !output.status.success() {
            let message = String::from_utf8(output.stderr).unwrap();
            assert!(
                message.contains("used a NOT that is no longer true"),
                "{message}"
            );
            // The graph has what follows without the rule file.
            let named = scene.facts(&["--rules", "rdfs-core", "d.ttl"]);
            assert_eq!(Scene::read(output.stdout), named, "round {round}: {text}");
            continue;
        }
        let plain = |facts: &Facts| -> Facts {
            let is_plain = |fact: &&Triple| !fact[1].text().contains("rdf");
            facts.iter().filter(is_plain).cloned().collect()
        };
        let found = read(
            &scene.facts(
                &arguments[..2]
                    .iter()
                    .chain(&["d.ttl"])
                    .copied()
                    .collect::<Vec<_>>(),
            ),
        );
        let found = plain(&found);
        let expected = Rule::supported(&rules, data.clone(), &found);
        assert_eq!(found, expected, "round {round}: {lines}{text}");
    }
    assert!(ended.iter().all(|count| count * 10 >= rounds), "{ended:?}");
}
