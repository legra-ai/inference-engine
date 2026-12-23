//! The inconsistency rules of OWL 2 RL over the stores of a caller.
mod naive;
#[cfg(feature = "cli")]
mod nemo_support;
mod owl_support;
mod support;
use datalog_structural_model::{Atom, Literal, Program, Term};
use inference_engine::reasoning::{
    OwlInconsistencyRule, OwlViolation, OwlViolationSink, Reasoner, ReasoningError, RuleBlock,
    RuleSelection,
};
use naive::{Naive, Triple};
use owl_support::{Graph, Numbers};
use rdf_reasoning::OwlContradictionRuleId;
use std::{collections::BTreeSet, io};
use support::{Store, limits};

/// Keeps every violation.
#[derive(Default)]
struct Kept(Vec<OwlViolation<u64>>);
impl OwlViolationSink for Kept {
    type Term = u64;
    type Error = io::Error;
    async fn record(&mut self, violation: OwlViolation<u64>) -> io::Result<()> {
        self.0.push(violation);
        Ok(())
    }
}
fn reasoner(blocks: impl IntoIterator<Item = RuleBlock>) -> Reasoner {
    let blocks = blocks.into_iter().chain([RuleBlock::OwlConsistency]);
    let selection: RuleSelection = blocks.collect();
    Reasoner::for_rules(&selection, limits(4000, 64, 10_000_000))
}
async fn found(reasoner: &Reasoner, store: &mut Store) -> Vec<OwlViolation<u64>> {
    let mut kept = Kept::default();
    reasoner
        .run_with_violations(store, &mut kept)
        .await
        .unwrap();
    kept.0
}
/// The premises of a rule with an IRI for each variable, and the literal 0 where the
/// rule has that.
fn premises(rule: OwlContradictionRuleId, store: &mut Store) -> Vec<Triple> {
    let definition = rule.definition();
    let atoms = definition.body.iter().map(|literal| match literal {
        Literal::Positive(atom) => atom,
        _ => unreachable!("positive clauses"),
    });
    let (facts, zeros): (Vec<&Atom>, Vec<&Atom>) = atoms.partition(|atom| atom.terms.len() == 3);
    let mut ground = |term: &Term| match term {
        Term::Variable(name) => store.iri(&format!("urn:var:{}", name.as_str())),
        Term::Constant(iri) => store.iri(iri.as_str()),
        _ => unreachable!("flat clauses"),
    };
    let zeros = zeros.iter().map(|atom| ground(&atom.terms[0])).collect();
    let fact = |atom: &&Atom| std::array::from_fn(|i| ground(&atom.terms[i]));
    let facts = facts.iter().map(fact).collect();
    store.zeros = Some(zeros);
    facts
}

#[test]
fn the_block_has_every_rule_but_that_for_datatypes_and_derives_nothing() {
    let selection: RuleSelection = [RuleBlock::OwlConsistency].into_iter().collect();
    assert_eq!(selection.rules().count(), 0);
    let checks: Vec<_> = selection.checks().collect();
    assert_eq!(checks, OwlContradictionRuleId::ALL);
    assert_eq!(checks.len(), 12);
    assert_eq!(selection.pair_checks().count(), 4);
    assert!(selection.summary().contains("not OWL 2 RL"));
    let others = RuleBlock::ALL
        .into_iter()
        .filter(|b| *b != RuleBlock::OwlConsistency);
    assert_eq!(others.collect::<RuleSelection>().checks().count(), 0);
}

#[tokio::test]
async fn each_rule_needs_all_of_its_premises_and_reports_them() {
    for rule in OwlContradictionRuleId::ALL.iter().copied() {
        let mut store = Store::default();
        let facts = premises(rule, &mut store);
        let zeros = store.zeros.clone();
        store.asserted.extend(facts.iter().copied());
        let reasoner = reasoner([]);
        let violations = found(&reasoner, &mut store).await;
        let expected = violations.iter().find(|v| v.rule == rule.into());
        let violation = expected.unwrap_or_else(|| panic!("{rule:?} finds nothing"));
        assert_eq!(violation.premises.as_slice(), facts, "{rule:?}");
        assert!(facts.contains(violation.statement()));
        // Nothing is derived and nothing goes away.
        assert!(store.inferred.is_empty());
        let strict = reasoner.run(&mut store).await;
        assert!(matches!(strict, Err(ReasoningError::Inconsistent)));
        for missing in &facts {
            let mut store = Store::default();
            premises(rule, &mut store);
            store
                .asserted
                .extend(facts.iter().filter(|fact| *fact != missing));
            let violations = found(&reasoner, &mut store).await;
            assert!(violations.iter().all(|v| v.rule != rule.into()), "{rule:?}");
        }
        if zeros.is_some_and(|zeros| !zeros.is_empty()) {
            let mut store = Store::default();
            store.asserted.extend(premises(rule, &mut Store::default()));
            premises(rule, &mut store);
            store.zeros = Some(BTreeSet::new());
            assert!(found(&reasoner, &mut store).await.is_empty(), "{rule:?}");
            // A store that cannot tell is an error and not an answer.
            store.zeros = None;
            let unknown = reasoner
                .run_with_violations(&mut store, &mut Kept::default())
                .await;
            assert!(matches!(unknown, Err(ReasoningError::UnknownCardinality)));
        }
    }
}

/// Data over few names with every construct that the rules read.
fn contradictions(seed: u64) -> Graph {
    let mut n = Numbers(seed);
    let mut g = Graph::default();
    for _ in 0..24 + n.below(16) {
        let mut name = |kind: &str, count| format!("urn:{kind}{}", n.below(count));
        let (x, y) = (name("x", 4), name("x", 4));
        let (p, q) = (name("p", 3), name("p", 3));
        let (c, d) = (name("c", 4), name("c", 4));
        let (r, count) = (name("c", 2), name("n", 3));
        match n.below(20) {
            0 => g.add(&p, "rdf:type", "owl:IrreflexiveProperty"),
            1 => g.add(&p, "rdf:type", "owl:AsymmetricProperty"),
            2 => g.add(&p, "owl:propertyDisjointWith", &q),
            3 => g.add(&c, "owl:disjointWith", &d),
            4 => g.add(&c, "owl:complementOf", &d),
            5 => g.add(&c, "rdfs:subClassOf", "owl:Nothing"),
            6 => {
                g.add(&x, "owl:sourceIndividual", &y);
                g.add(&x, "owl:assertionProperty", &p);
                let target = ["owl:targetIndividual", "owl:targetValue"][n.below(2) as usize];
                g.add(&x, target, &format!("urn:x{}", n.below(4)));
            }
            7 => {
                g.add(&r, "owl:onProperty", &p);
                let most = ["owl:maxCardinality", "owl:maxQualifiedCardinality"];
                g.add(&r, most[n.below(2) as usize], &count);
                let class = [&d, "owl:Thing"][n.below(2) as usize];
                g.add(&r, "owl:onClass", class);
            }
            8 => g.add(&c, "rdfs:subClassOf", &d),
            9 => g.add(&p, "rdfs:subPropertyOf", &q),
            10 => g.add(&p, "rdf:type", "owl:SymmetricProperty"),
            11 => g.add(&x, "owl:sameAs", &y),
            12 => g.add(&x, "owl:differentFrom", &y),
            13..16 => g.add(&x, "rdf:type", &c),
            _ => g.add(&x, &p, &y),
        }
    }
    g
}

/// What contradicts what is a matter of the closure, not of how it is derived.
#[tokio::test]
async fn random_graphs_have_the_violations_that_plain_joins_find() {
    let blocks = [RuleBlock::RdfsCore, RuleBlock::OwlRelational];
    let rules: Vec<_> = blocks
        .into_iter()
        .collect::<RuleSelection>()
        .rules()
        .collect();
    let checks = OwlContradictionRuleId::ALL.iter();
    let checks: Vec<_> = checks.map(|rule| (*rule, rule.definition())).collect();
    let program = Program {
        rules: rules
            .iter()
            .map(|rule| rule.definition())
            .chain(checks.iter().map(|(_, rule)| rule.clone()))
            .collect(),
    };
    let derivation = Program {
        rules: program.rules[..rules.len()].to_vec(),
    };
    let reasoner = reasoner(blocks);
    let mut rules_seen = BTreeSet::new();
    for seed in 0..60 {
        let mut store = Store::default();
        for triple in &contradictions(seed).0 {
            let triple = triple.each_ref().map(|iri| store.iri(iri));
            store.asserted.insert(triple);
        }
        // Two spellings of 0, and another number.
        let zeros = BTreeSet::from(["urn:n0", "urn:n1"].map(|iri| store.iri(iri)));
        store.zeros = Some(zeros.clone());
        let naive = Naive::new(&program, |iri| store.iri(iri));
        let closure = Naive::new(&derivation, |iri| store.iri(iri)).close(&store.asserted);
        let mut expected = Vec::new();
        for (rule, definition) in &checks {
            let matches = naive.matches(definition, &closure, |term| zeros.contains(&term));
            expected.extend(
                matches
                    .into_iter()
                    .map(|premises| (OwlInconsistencyRule::from(*rule), premises)),
            );
        }
        let violations = found(&reasoner, &mut store).await;
        for violation in &violations {
            rules_seen.insert(violation.rule);
            for premise in violation.premises.as_slice() {
                assert!(closure.contains(premise), "seed {seed}: {violation:?}");
            }
        }
        let all: BTreeSet<_> = store.asserted.union(&store.inferred).copied().collect();
        assert!(all == closure, "seed {seed}");
        let mut violations: Vec<_> = violations
            .into_iter()
            .map(|v| (v.rule, v.premises.as_slice().to_vec()))
            .collect();
        violations.sort();
        expected.sort();
        assert_eq!(violations, expected, "seed {seed}");
    }
    assert_eq!(rules_seen.len(), 12, "every rule has matched somewhere");
}

/// The same with Nemo, an engine that shares no code with this one. `IE_NEMO` names it.
#[cfg(feature = "cli")]
#[tokio::test]
async fn nemo_finds_the_same_violations() {
    let Some(nemo) = nemo_support::Nemo::installed() else {
        return;
    };
    let blocks = [RuleBlock::RdfsCore, RuleBlock::OwlRelational];
    let selection: RuleSelection = blocks.into_iter().collect();
    let program = Program {
        rules: selection.rules().map(|rule| rule.definition()).collect(),
    };
    let reasoner = reasoner(blocks);
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("input.nt");
    let mut agreed = 0;
    for seed in 1000..1006 {
        let graph = contradictions(seed);
        std::fs::write(&input, graph.n_triples()).unwrap();
        let mut store = Store::default();
        for triple in &graph.0 {
            let triple = triple.each_ref().map(|iri| store.iri(iri));
            store.asserted.insert(triple);
        }
        store.zeros = Some(["urn:n0", "urn:n1"].map(|iri| store.iri(iri)).into());
        let violations = found(&reasoner, &mut store).await;
        for rule in OwlContradictionRuleId::ALL.iter().copied() {
            let definition = rule.definition();
            let atoms = definition.body.iter().map(|literal| match literal {
                Literal::Positive(atom) => atom,
                _ => unreachable!("positive clauses"),
            });
            let atoms: Vec<_> = atoms.filter(|atom| atom.terms.len() == 3).collect();
            let terms = || atoms.iter().flat_map(|atom| &atom.terms);
            let names: BTreeSet<&str> = terms()
                .filter_map(|term| match term {
                    Term::Variable(name) => Some(name.as_str()),
                    _ => None,
                })
                .collect();
            let names: Vec<_> = names.into_iter().collect();
            let rows = nemo.matches(&program, &input, &definition, &names, &["urn:n0", "urn:n1"]);
            let mut term = |term: &Term, row: &[String]| match term {
                Term::Variable(name) => {
                    let place = names.iter().position(|known| *known == name.as_str());
                    store.iri(&row[place.unwrap()])
                }
                Term::Constant(iri) => store.iri(iri.as_str()),
                _ => unreachable!("flat clauses"),
            };
            let expected: BTreeSet<Vec<Triple>> = rows
                .iter()
                .map(|row| {
                    let fact = |atom: &&Atom| std::array::from_fn(|i| term(&atom.terms[i], row));
                    atoms.iter().map(fact).collect()
                })
                .collect();
            let own = violations
                .iter()
                .filter(|violation| violation.rule == rule.into());
            let own: BTreeSet<_> = own.map(|v| v.premises.as_slice().to_vec()).collect();
            assert_eq!(own, expected, "seed {seed} {rule:?}");
            agreed += own.len();
        }
    }
    assert!(agreed > 50, "{agreed}");
}
