//! `NOT` with a store of the caller, which leaves all matching to the executor.
use inference_engine::{
    reasoning::{Evidence, Reasoner, ReasoningError, RuleBlock, RuleReference, RuleSelection},
    sparql_rl::{ExecutableRuleSet, ParseOptions, RuleLimits, RuleSet},
};
use std::collections::{BTreeMap, BTreeSet};

mod sparql_rl_naive;
mod support;
use sparql_rl_naive::{Choices, Facts, Part, Rule, Term, Triple, read};
use support::{Store, limits};

const PREFIXES: &str = "PREFIX : <http://example/>\n\
    PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>\n";

fn executable(text: &str) -> ExecutableRuleSet {
    let text = [PREFIXES, text].concat();
    let limits = RuleLimits::standard();
    let set = RuleSet::parse(&text, &ParseOptions::default(), &limits).unwrap();
    set.check(&limits).unwrap().executable(&limits).unwrap()
}
/// A store that knows every term, with some facts.
async fn store(data: &str, hide_additions: bool) -> Store {
    let mut store = Store {
        structure: Some(BTreeMap::new()),
        ..Store::default()
    };
    let data = executable(&format!("DATA {{ {data} }}"));
    let reasoner = Reasoner::for_program(data.program().clone(), limits(4096, 8, 4096));
    reasoner.run(&mut store).await.unwrap();
    store.asserted = std::mem::take(&mut store.inferred);
    store.evidence.clear();
    store.hide_additions = hide_additions;
    store
}
fn name(store: &Store, term: u64) -> String {
    let name = match term {
        support::TYPE => "rdf:type",
        support::SUBCLASS => "rdfs:subClassOf",
        term => {
            let mut names = store.iris.iter();
            names.find(|(_, known)| **known == term).unwrap().0
        }
    };
    let name = name.replace("http://www.w3.org/2000/01/rdf-schema#", "rdfs:");
    name.replace("http://example/", "").replace(['<', '>'], "")
}
/// Everything in the store about the properties of a test.
fn all(store: &Store) -> Facts {
    let facts = store.asserted.union(&store.inferred);
    let facts = facts.map(|fact| fact.map(|term| name(store, term)).join(" "));
    let facts: BTreeSet<_> = facts.filter(|fact| !fact.contains("rdf")).collect();
    read(&facts)
}
fn text(facts: &Facts) -> String {
    facts
        .iter()
        .map(|fact| Term::texts(fact) + " .\n")
        .collect()
}

#[tokio::test]
async fn random_rules_with_not_match_a_naive_evaluation() {
    let mut choices = Choices(20_261_227);
    let mut ended = [0; 2];
    let rounds = Choices::rounds(60);
    for round in 0..rounds {
        let data: Facts = (0..20)
            .map(|_| choices.triple(0, &mut Choices::name))
            .collect();
        let layers: Vec<_> = (1..=3)
            .map(|layer| [choices.layered_rule(layer), choices.layered_rule(layer)])
            .collect();
        let mut rules = layers.concat();
        let written: String = rules.iter().rev().map(Rule::text).collect();
        let program = executable(&written);
        let mut expected = data.clone();
        for layer in &layers {
            Rule::fixpoint(layer, &mut expected);
        }
        for hidden in [false, true] {
            let mut store = store(&text(&data), hidden).await;
            let limits = limits(4096, 64, 50_000_000);
            let reasoner = Reasoner::for_program(program.program().clone(), limits);
            reasoner.run(&mut store).await.unwrap();
            assert_eq!(all(&store), expected, "round {round}: {written}");
        }

        // Together with a property below another one, some results would be wrong.
        let mut property = |names: [&str; 4]| {
            let name = names[choices.below(4) as usize];
            Term::Name(name.to_owned())
        };
        let lower = property(["layer1", "layer2", "layer3", "layer3"]);
        let upper = property(["p", "q", "layer1", "layer2"]);
        let variable = |name: &str| Term::Variable(name.to_owned());
        rules.push(Rule {
            head: [variable("s"), upper.clone(), variable("o")],
            body: vec![Part::Match([variable("s"), lower.clone(), variable("o")])],
        });
        let more = format!("{} rdfs:subPropertyOf {} .", lower.text(), upper.text());
        let mut outcomes = Vec::new();
        for hidden in [false, true] {
            let mut store = store(&(text(&data) + &more), hidden).await;
            let named = RuleSelection::default().with(RuleBlock::RdfsCore);
            let reasoner = Reasoner::for_rules(&named, limits(4096, 64, 50_000_000));
            let reasoner = reasoner.with_program(program.program());
            let result = reasoner.run(&mut store).await;
            outcomes.push(result.is_ok());
            let found = all(&store);
            match result {
                Ok(_) => {
                    let expected = Rule::supported(&rules, data.clone(), &found);
                    assert_eq!(found, expected, "round {round}: {more}{written}");
                }
                Err(ReasoningError::NegationOverturned { rule }) => {
                    let overturned = store.overturned.take().unwrap();
                    assert_eq!(overturned.rule, rule);
                    assert!(matches!(rule, RuleReference::Program(_)));
                    assert!(overturned.facts.iter().count() > 0);
                    for fact in overturned.facts.iter() {
                        let known = store.asserted.contains(fact) || store.inferred.contains(fact);
                        assert!(known, "round {round}");
                    }
                }
                Err(error) => panic!("round {round}: {error}"),
            }
        }
        assert_eq!(outcomes[0], outcomes[1], "round {round}: {more}{written}");
        ended[usize::from(outcomes[0])] += 1;
    }
    assert!(ended.iter().all(|count| count * 20 >= rounds), "{ended:?}");
}

/// The values of a `NOT` are no fact, and no proof names them.
#[tokio::test]
async fn a_proof_has_the_premises_and_not_what_is_absent() {
    let rules = executable("RULE { ?x :ok ?y } WHERE { ?x :p ?y NOT { ?x :q ?z . ?z :r ?y } }");
    let mut store = store(":a :p :b . :a :q :c", false).await;
    let reasoner = Reasoner::for_program(rules.program().clone(), limits(64, 8, 4096));
    let report = reasoner.run(&mut store).await.unwrap();
    assert_eq!((report.inferred, store.evidence.len()), (1, 1));
    let Evidence::Rule { premises, .. } = &store.evidence[0].evidence else {
        panic!("a rule derived it");
    };
    let premises: Vec<Triple> = premises
        .iter()
        .map(|fact| fact.map(|term| Term::Name(name(&store, term))))
        .collect();
    assert_eq!(premises.len(), 1);
    assert_eq!(Term::texts(&premises[0]), ":a :p :b");
}
