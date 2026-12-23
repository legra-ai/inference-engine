//! The terms that a selection says it reads, against those that the engine asks a store for.
#![cfg(feature = "cli")]
mod support;
use datalog_structural_model::{Atom, Rule, Term};
use inference_engine::reasoning::{
    Cardinality, Inference, Reasoner, ReasoningStore, RepresentativeStore, RuleBlock, RuleSelection,
};
use std::{collections::BTreeSet, io};
use support::{Snapshot, Store, limits};

const OWL: &str = "http://www.w3.org/2002/07/owl#";

/// A store that remembers which IRIs it was asked for.
#[derive(Default)]
struct Asked {
    store: Store,
    // bounded: the names of the finite rule catalogue.
    iris: BTreeSet<String>,
}
impl ReasoningStore for Asked {
    type Term = u64;
    type Error = io::Error;
    type Snapshot = Snapshot;
    async fn resolve_iri(&mut self, iri: &str) -> io::Result<u64> {
        self.iris.insert(iri.to_owned());
        self.store.resolve_iri(iri).await
    }
    async fn snapshot(&mut self) -> io::Result<Snapshot> {
        self.store.snapshot().await
    }
    async fn contains(&mut self, triple: &[u64; 3]) -> io::Result<bool> {
        self.store.contains(triple).await
    }
    async fn insert_inferred(&mut self, inference: Inference<u64>) -> io::Result<bool> {
        self.store.insert_inferred(inference).await
    }
    async fn cardinality(&mut self, literal: &u64) -> io::Result<Cardinality> {
        self.store.cardinality(literal).await
    }
    fn is_cancelled(&self) -> bool {
        self.store.is_cancelled()
    }
}
/// No fact of these tests makes terms equal.
impl RepresentativeStore for Asked {
    async fn linked(&mut self, _: &u64) -> io::Result<Option<u64>> {
        Ok(None)
    }
    async fn link(&mut self, _: u64, _: u64) -> io::Result<()> {
        Err(io::Error::other("nothing is equal"))
    }
    async fn precedes(&mut self, first: &u64, second: &u64) -> io::Result<bool> {
        Ok(first < second)
    }
    async fn has_value(&mut self, _: &u64) -> io::Result<bool> {
        Ok(false)
    }
    async fn same_value(&mut self, _: &u64, _: &u64) -> io::Result<bool> {
        Ok(false)
    }
}

/// Every IRI that the engine names while it applies a selection, with and without
/// representatives of equal terms.
async fn asked(selection: &RuleSelection) -> BTreeSet<String> {
    let reasoner = Reasoner::for_rules(selection, limits(4000, 200, 1_000_000));
    let mut plain = Asked::default();
    plain.store.asserted.insert([1, 2, 3]);
    reasoner.run(&mut plain).await.unwrap();
    let mut merging = Asked::default();
    merging.store.asserted.insert([1, 2, 3]);
    reasoner
        .run_with_representatives(&mut merging)
        .await
        .unwrap();
    plain.iris.into_iter().chain(merging.iris).collect()
}
/// The constants that rules only conclude. The engine names them, but reads none.
fn concluded(selection: &RuleSelection) -> BTreeSet<String> {
    let catalogue = selection.rules().map(|rule| rule.definition());
    let lists = selection.list_rules().flat_map(|clause| {
        let rules = clause.rules(std::num::NonZeroUsize::MIN);
        rules.unwrap().collect::<Vec<_>>()
    });
    let rules = catalogue.chain(lists);
    rules.flat_map(|rule| head(&rule)).collect()
}
fn head(rule: &Rule) -> Vec<String> {
    let constant = |term: &Term| match term {
        Term::Constant(iri) => Some(iri.as_str().to_owned()),
        _ => None,
    };
    let atoms = rule.head.atoms().map(|(_, atom)| atom);
    atoms
        .flat_map(|atom: &Atom| atom.terms.iter().filter_map(constant))
        .collect()
}
fn read(terms: impl Iterator<Item = datalog_structural_model::ConstantSymbol>) -> BTreeSet<String> {
    let mut read = BTreeSet::new();
    for term in terms {
        let new = read.insert(term.as_str().to_owned());
        assert!(new, "{} comes twice", term.as_str());
    }
    read
}
fn owl<'a>(names: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    let names = names.into_iter();
    names.map(|name| format!("{OWL}{name}")).collect()
}

#[tokio::test]
async fn a_selection_reads_exactly_the_terms_that_the_engine_asks_for() {
    for block in RuleBlock::ALL {
        let selection = RuleSelection::default().with(block);
        let (asked, read) = (asked(&selection).await, read(selection.read_terms()));
        let concluded = concluded(&selection);
        let untold: Vec<_> = asked
            .iter()
            .filter(|iri| !read.contains(*iri) && !concluded.contains(*iri))
            .collect();
        assert!(untold.is_empty(), "{block} also reads {untold:?}");
        let unread: Vec<_> = read.difference(&asked).collect();
        assert!(unread.is_empty(), "{block} does not read {unread:?}");
    }
}

#[test]
fn a_selection_reads_what_its_blocks_read() {
    for block in RuleBlock::ALL {
        let selection = RuleSelection::default().with(block);
        let blocks = selection.blocks().flat_map(RuleBlock::read_terms);
        let blocks: BTreeSet<_> = blocks.map(|term| term.as_str().to_owned()).collect();
        assert_eq!(read(selection.read_terms()), blocks, "{block}");
    }
    assert_eq!(RuleSelection::default().read_terms().count(), 0);
}

#[test]
fn a_block_tells_its_own_terms_only() {
    let of = |block: RuleBlock| -> BTreeSet<String> {
        let terms = read(block.read_terms()).into_iter();
        terms.filter(|iri| iri.starts_with(OWL)).collect()
    };
    for block in [
        RuleBlock::RdfsSubclass,
        RuleBlock::RdfsOwlCommon,
        RuleBlock::RdfsCore,
    ] {
        assert_eq!(of(block), owl([]), "{block}");
    }
    assert!(of(RuleBlock::OwlRelational).is_superset(&owl([
        "TransitiveProperty",
        "SymmetricProperty",
        "inverseOf",
        "someValuesFrom",
    ])));
    let chains = [
        "propertyChainAxiom",
        "intersectionOf",
        "unionOf",
        "oneOf",
        "sameAs",
    ];
    assert_eq!(of(RuleBlock::OwlLists), owl(chains));
    assert_eq!(
        of(RuleBlock::OwlEquality),
        owl([
            "sameAs",
            "differentFrom",
            "FunctionalProperty",
            "InverseFunctionalProperty",
            "hasKey",
            "maxCardinality",
            "maxQualifiedCardinality",
            "onProperty",
            "onClass",
            "Thing",
        ])
    );
    assert!(of(RuleBlock::OwlConsistency).is_superset(&owl([
        "AllDifferent",
        "members",
        "distinctMembers",
        "AllDisjointClasses",
        "AllDisjointProperties",
        "disjointWith",
    ])));
    for block in RuleBlock::ALL {
        let none = owl(["hasSelf", "minCardinality", "ReflexiveProperty"]);
        assert!(of(block).is_disjoint(&none), "{block}");
    }
}
