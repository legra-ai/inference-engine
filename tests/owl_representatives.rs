//! The library with representatives of equal terms, and the proof of each fact.
#![cfg(feature = "cli")]
mod naive;
mod owl_support;
mod same_as_support;
mod support;
use inference_engine::reasoning::{
    Cardinality, EqualityConflictReason, Evidence, Inference, Reasoner, ReasoningStore,
    RepresentativeError, RepresentativeStore, RuleBlock, RunReport,
};
use naive::Triple;
use rdf_reasoning::OwlDatatypeRuleId;
use same_as_support::{Names, ONES, Statements, all_rules, blocks, contradicts, equalities, naive};
use std::{collections::BTreeMap, io};
use support::{Snapshot, Store, limits};

/// A store with links, whose terms have names.
struct Linked {
    store: Store,
    names: Names,
    // bounded: the terms of one test graph.
    links: BTreeMap<u64, u64>,
    /// Literals of the graph with one value: each with the next one.
    // bounded: the literals of the tests.
    equal: Vec<[u64; 2]>,
}
impl Linked {
    fn new(graph: &Statements) -> Self {
        let mut names = Names::default();
        let facts = graph.facts(&mut names);
        let mut values = BTreeMap::<usize, Vec<u64>>::new();
        for (literal, value) in names.values() {
            if facts.iter().any(|[_, _, o]| *o == literal) {
                values.entry(value).or_default().push(literal);
            }
        }
        let pairs = values.values().flat_map(|of| of.array_windows().copied());
        Self {
            equal: pairs.collect(),
            store: Store::new(facts),
            names,
            links: BTreeMap::new(),
        }
    }
    async fn run(&mut self) -> Result<RunReport, RepresentativeError<u64, io::Error>> {
        Self::reasoner().run_with_representatives(self).await
    }
    fn reasoner() -> Reasoner {
        Reasoner::for_rules(&blocks(), limits(4000, 200, 1_000_000_000))
    }
    /// Every fact has a proof from facts that were known before it.
    fn check_proofs(&mut self) {
        let program = all_rules(&blocks());
        let naive = naive(&program, &mut self.names);
        naive.check_proofs(&self.store.asserted, &self.store.evidence);
        assert_eq!(self.store.evidence.len(), self.store.inferred.len());
    }
}
impl ReasoningStore for Linked {
    type Term = u64;
    type Error = io::Error;
    type Snapshot = Snapshot;
    async fn resolve_iri(&mut self, iri: &str) -> io::Result<u64> {
        Ok(self.names.iri(iri))
    }
    async fn snapshot(&mut self) -> io::Result<Snapshot> {
        self.store.snapshot().await
    }
    async fn contains(&mut self, triple: &Triple) -> io::Result<bool> {
        self.store.contains(triple).await
    }
    async fn insert_inferred(&mut self, inference: Inference<u64>) -> io::Result<bool> {
        self.store.insert_inferred(inference).await
    }
    async fn next_equal_values(&mut self) -> io::Result<Option<[u64; 2]>> {
        Ok(self.equal.pop())
    }
    async fn cardinality(&mut self, literal: &u64) -> io::Result<Cardinality> {
        Ok(match ONES.contains(&self.names.text(*literal)) {
            true => Cardinality::One,
            false => Cardinality::Other,
        })
    }
    fn is_cancelled(&self) -> bool {
        self.store.is_cancelled()
    }
}
impl RepresentativeStore for Linked {
    async fn linked(&mut self, term: &u64) -> io::Result<Option<u64>> {
        Ok(self.links.get(term).copied())
    }
    async fn link(&mut self, term: u64, to: u64) -> io::Result<()> {
        self.links.insert(term, to);
        Ok(())
    }
    async fn precedes(&mut self, first: &u64, second: &u64) -> io::Result<bool> {
        Ok(first < second)
    }
    async fn has_value(&mut self, term: &u64) -> io::Result<bool> {
        Ok(self.names.value(*term).is_some())
    }
    async fn same_value(&mut self, first: &u64, second: &u64) -> io::Result<bool> {
        Ok(self.names.value(*first) == self.names.value(*second))
    }
}

#[tokio::test]
async fn every_fact_about_a_member_has_a_proof_from_the_representatives() {
    let program = all_rules(&blocks());
    let reasoner = Linked::reasoner();
    let (mut agreed, mut conflicts) = (0, 0);
    for seed in 0..60 {
        let graph = equalities(seed);
        for hide_additions in [false, true] {
            let mut store = Linked::new(&graph);
            store.store.hide_additions = hide_additions;
            let names = &mut store.names;
            let plain = naive(&program, names);
            let Some(closure) = plain.close_within(&store.store.asserted, 1200) else {
                continue;
            };
            let contradiction = contradicts(&mut store.names, &closure);
            match store.run().await {
                Err(RepresentativeError::Conflict(conflict)) => {
                    assert!(contradiction, "seed {seed}: {conflict:?}");
                    let known = store.store.asserted.union(&store.store.inferred);
                    assert!(known.into_iter().any(|fact| *fact == conflict.statement));
                    conflicts += 1;
                    continue;
                }
                Err(RepresentativeError::FixedTerms(_)) => continue,
                result => result.unwrap(),
            };
            assert!(!contradiction, "seed {seed}");
            store.check_proofs();
            assert!(store.store.inferred.is_subset(&closure), "seed {seed}");
            for fact in &closure {
                let follows = reasoner.state_member_fact(&mut store, fact).await;
                assert!(follows.unwrap(), "seed {seed}: {fact:?}");
            }
            store.check_proofs();
            let all: std::collections::BTreeSet<_> = store
                .store
                .asserted
                .union(&store.store.inferred)
                .copied()
                .collect();
            assert_eq!(all, closure, "seed {seed}");
            let nothing = [store.names.iri("urn:nothing"); 3];
            let follows = reasoner.state_member_fact(&mut store, &nothing).await;
            assert!(!follows.unwrap());
            agreed += 1;
        }
    }
    assert!(agreed > 40 && conflicts > 10, "{agreed} {conflicts}");
}

/// A class of `n` terms takes some facts for each of them, and not `n²`.
#[tokio::test]
async fn large_classes_take_facts_in_proportion_to_their_terms() {
    const TERMS: u64 = 200;
    let mut values = Statements::default();
    values.add("urn:f", "rdf:type", "owl:FunctionalProperty");
    let mut chain = Statements::default();
    for i in 0..TERMS {
        values.add("urn:s", "urn:f", &format!("urn:v{i}"));
        let (a, b) = ((i * 77 + 5) % TERMS, (i * 77 + 6) % TERMS);
        chain.add(&format!("urn:c{a}"), "owl:sameAs", &format!("urn:c{b}"));
    }
    for graph in [values, chain] {
        let mut store = Linked::new(&graph);
        store.run().await.unwrap();
        store.check_proofs();
        let inferred = store.store.inferred.len() as u64;
        assert!(inferred < 20 * TERMS, "{inferred}");
    }
}

#[tokio::test]
async fn terms_that_cannot_be_equal_end_the_run() {
    let mut values = Statements::default();
    values.add("urn:p", "rdf:type", "owl:FunctionalProperty");
    values.add("urn:s", "urn:p", "\"1\"");
    values.add("urn:s", "urn:p", "\"x\"@en");
    let mut store = Linked::new(&values);
    let Err(RepresentativeError::Conflict(conflict)) = store.run().await else {
        panic!("two values are not equal");
    };
    let expected = EqualityConflictReason::DifferentValues(conflict.terms);
    assert_eq!(conflict.reason, expected);
    assert!(store.store.asserted.contains(&conflict.statement));

    for other in ["rdfs:domain", "\"1\""] {
        let mut names = Statements::default();
        names.add("rdfs:range", "owl:sameAs", other);
        let result = Linked::new(&names).run().await;
        let Err(error @ RepresentativeError::FixedTerms(_)) = result else {
            panic!("{other}: {result:?}");
        };
        assert!(error.to_string().contains("the rules tell apart"));
    }
}

#[tokio::test]
async fn without_equality_the_run_is_the_ordinary_one() {
    let graph = equalities(3);
    let rules = [RuleBlock::RdfsCore, RuleBlock::OwlRelational];
    let reasoner = Reasoner::for_rules(&rules.into_iter().collect(), limits(4000, 200, 1 << 40));
    let (mut plain, mut linked) = (Linked::new(&graph), Linked::new(&graph));
    reasoner.run(&mut plain).await.unwrap();
    reasoner
        .run_with_representatives(&mut linked)
        .await
        .unwrap();
    assert_eq!(plain.store.inferred, linked.store.inferred);
    assert!(linked.links.is_empty());
}

/// Both ways to run the rules start with what the store says about values, and prove it by
/// the clause of the standard.
#[tokio::test]
async fn literals_with_one_value_are_equal_by_dt_eq() {
    let program = all_rules(&blocks());
    let mut graph = Statements::default();
    graph.add("urn:code", "rdf:type", "owl:InverseFunctionalProperty");
    graph.add("urn:a", "urn:code", ONES[0]);
    graph.add("urn:b", "urn:code", ONES[1]);
    for with_representatives in [false, true] {
        let mut store = Linked::new(&graph);
        let equal = store.equal[0];
        if with_representatives {
            store.run().await.unwrap();
            store.check_proofs();
        } else {
            Linked::reasoner().run(&mut store).await.unwrap();
            let names = &mut store.names;
            naive(&program, names).check_proofs(&store.store.asserted, &store.store.evidence);
        }
        let proof = store
            .store
            .evidence
            .iter()
            .find_map(|proof| match &proof.evidence {
                Evidence::EqualValues { rule, literals } => Some((*rule, *literals)),
                _ => None,
            });
        assert_eq!(proof, Some((OwlDatatypeRuleId::DtEq, equal)));
        let [a, b] = ["urn:a", "urn:b"].map(|iri| store.names.iri(iri));
        let same_as = store.names.of(&Statements::expand("owl:sameAs"));
        let known = &store.store.inferred;
        assert!(known.contains(&[a, same_as, b]) || known.contains(&[b, same_as, a]));
    }
}
