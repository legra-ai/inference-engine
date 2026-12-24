//! Capped, test-only graph adapter; never used by production execution.

use inference_engine::reasoning::{
    Cardinality, Inference, MalformedList, OverturnedNegation, Rdf12TripleTermStore,
    Rdf12WitnessStore, ReasoningStore, RuleConstant, RunLimits, TripleCursor, TripleSource,
    TripleTermParts,
};
use rdf_reasoning::Rdf12ExistentialAxiomId;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    num::{NonZeroU32, NonZeroU64},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub const TYPE: u64 = 1;
pub const SUBCLASS: u64 = 2;
type Triple = [u64; 3];

pub struct Cursor(std::vec::IntoIter<Triple>, bool);

impl TripleCursor for Cursor {
    type Term = u64;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<Triple>> {
        let next = self.0.next();
        if next.is_none() && self.1 {
            return Err(io::Error::other("cursor failed after rows"));
        }
        Ok(next)
    }
}

pub struct Snapshot(BTreeSet<Triple>, bool, bool, bool, Arc<Structure>);
/// The components of the triple terms that a program names.
// bounded: the constants of one test program.
type Structure = Option<BTreeMap<u64, Triple>>;

impl TripleSource for Snapshot {
    type Term = u64;
    type Error = io::Error;
    type Cursor = Cursor;
    async fn scan(&self, pattern: [Option<u64>; 3]) -> io::Result<Cursor> {
        if self.2 && pattern.iter().all(Option::is_some) {
            return Ok(Cursor(vec![[0; 3]].into_iter(), false)); // bounded: one deliberately malformed probe row.
        }
        // bounded: these test fixtures contain at most 4096 tuples, enforced at insertion.
        Ok(Cursor(
            self.0
                .iter()
                .filter(|triple| {
                    pattern
                        .iter()
                        .zip(triple.iter())
                        .all(|(p, t)| p.is_none_or(|p| p == *t))
                })
                .copied()
                .collect::<Vec<_>>()
                .into_iter(),
            self.1,
        ))
    }
    async fn scan_added(
        &self,
        earlier: &Self,
        pattern: [Option<u64>; 3],
    ) -> io::Result<Option<Cursor>> {
        if self.3 {
            return Ok(None);
        }
        // bounded: a subset of one capped test snapshot.
        let added = self.0.difference(&earlier.0).copied().collect();
        Snapshot(added, self.1, self.2, false, self.4.clone())
            .scan(pattern)
            .await
            .map(Some)
    }
    async fn triple_term(&self, term: &u64) -> io::Result<TripleTermParts<u64>> {
        Ok(match self.4.as_ref() {
            None => TripleTermParts::Unknown,
            Some(terms) => match terms.get(term) {
                Some(parts) => TripleTermParts::Triple(*parts),
                None => TripleTermParts::Other,
            },
        })
    }
}

#[derive(Default)]
pub struct Store {
    pub asserted: BTreeSet<Triple>,
    pub inferred: BTreeSet<Triple>,
    pub evidence: Vec<Inference<u64>>,
    pub cancelled: bool,
    pub cancel_signal: Option<Arc<AtomicBool>>,
    pub fail_read: bool,
    pub fail_write: bool,
    pub fail_cursor: bool,
    pub mismatched_probe: bool,
    /// Snapshots do not tell which rows were added, so every round reads all.
    pub hide_additions: bool,
    pub fail_after_writes: Option<usize>,
    // bounded: at most four standard existential descriptors per capped test attempt.
    pub witnesses: BTreeMap<Rdf12ExistentialAxiomId, u64>,
    pub witness_scope: u64,
    // bounded: at most 1024 term constructions/depth entries per constructor fixture.
    pub constructed: BTreeMap<Triple, u64>,
    pub term_depths: BTreeMap<u64, u32>,
    pub snapshot_calls: u64,
    /// The literals with the value 0, if the store knows the values of literals.
    pub zeros: Option<BTreeSet<u64>>,
    /// The terms that are the number 1.
    // bounded: the terms of one test graph.
    pub ones: BTreeSet<u64>,
    /// What should have been a list.
    // bounded: the facts of one capped test graph.
    pub malformed: Vec<(Triple, MalformedList)>,
    /// The IRIs that a test may use beyond 256.
    pub more_iris: usize,
    pub iris: BTreeMap<String, u64>,
    /// The triple terms, if the store knows what they consist of.
    pub structure: Structure,
    /// A `NOT` that a later fact made wrong.
    pub overturned: Option<OverturnedNegation<u64>>,
}

impl Store {
    pub fn iri(&mut self, iri: &str) -> u64 {
        match iri {
            "http://www.w3.org/1999/02/22-rdf-syntax-ns#type" => return TYPE,
            "http://www.w3.org/2000/01/rdf-schema#subClassOf" => return SUBCLASS,
            _ => {}
        }
        if let Some(value) = self.iris.get(iri) {
            return *value;
        }
        assert!(
            self.iris.len() < 256 + self.more_iris,
            "bounded test vocabulary exhausted"
        );
        let value = 1000 + self.iris.len() as u64;
        self.iris.insert(iri.to_owned(), value);
        value
    }
    fn constant(&mut self, constant: &RuleConstant) -> u64 {
        match constant {
            RuleConstant::Iri(iri) => self.iri(iri.as_str()),
            RuleConstant::Triple(parts) => {
                let parts = parts.each_ref().map(|part| self.constant(part));
                let term = self.iri(&constant.to_string());
                self.structure.get_or_insert_default().insert(term, parts);
                term
            }
            constant => self.iri(&constant.to_string()),
        }
    }
    #[allow(dead_code, reason = "each test uses some of this")]
    pub fn new(asserted: impl IntoIterator<Item = Triple>) -> Self {
        // bounded: these test fixtures contain at most 4096 tuples, enforced at insertion.
        let mut store = Self::default();
        for triple in asserted {
            assert!(store.asserted.len() < 4096);
            store.asserted.insert(triple);
        }
        store
    }
}

impl ReasoningStore for Store {
    type Term = u64;
    type Error = io::Error;
    type Snapshot = Snapshot;
    async fn resolve_iri(&mut self, iri: &str) -> io::Result<u64> {
        Ok(self.iri(iri))
    }
    async fn resolve_constant(&mut self, constant: &RuleConstant) -> io::Result<Option<u64>> {
        let is_known = matches!(constant, RuleConstant::Iri(_)) || self.structure.is_some();
        Ok(is_known.then(|| self.constant(constant)))
    }
    async fn snapshot(&mut self) -> io::Result<Snapshot> {
        self.snapshot_calls += 1;
        if self.fail_read {
            return Err(io::Error::other("read failed"));
        }
        // bounded: these test fixtures contain at most 4096 tuples, enforced at insertion.
        Ok(Snapshot(
            self.asserted.union(&self.inferred).copied().collect(),
            self.fail_cursor,
            self.mismatched_probe,
            self.hide_additions,
            Arc::new(self.structure.clone()),
        ))
    }
    async fn contains(&mut self, triple: &Triple) -> io::Result<bool> {
        Ok(self.asserted.contains(triple) || self.inferred.contains(triple))
    }
    async fn insert_inferred(&mut self, inference: Inference<u64>) -> io::Result<bool> {
        if self.fail_write || self.fail_after_writes == Some(self.evidence.len()) {
            return Err(io::Error::other("write failed"));
        }
        if self.asserted.contains(&inference.triple) {
            return Ok(false);
        }
        assert!(self.asserted.len() + self.inferred.len() < 4096);
        let inserted = self.inferred.insert(inference.triple);
        if inserted {
            // bounded: these test fixtures contain at most 4096 consequences, enforced before insertion.
            self.evidence.push(inference);
        }
        Ok(inserted)
    }
    async fn cardinality(&mut self, literal: &u64) -> io::Result<Cardinality> {
        Ok(match &self.zeros {
            _ if self.ones.contains(literal) => Cardinality::One,
            None => Cardinality::Unknown,
            Some(zeros) if zeros.contains(literal) => Cardinality::Zero,
            Some(_) => Cardinality::Other,
        })
    }
    async fn malformed_list(&mut self, fact: Triple, reason: MalformedList) -> io::Result<()> {
        self.malformed.push((fact, reason));
        Ok(())
    }
    async fn overturned(&mut self, negation: OverturnedNegation<u64>) -> io::Result<()> {
        assert!(self.overturned.replace(negation).is_none());
        Ok(())
    }
    fn is_cancelled(&self) -> bool {
        self.cancelled
            || self
                .cancel_signal
                .as_ref()
                .is_some_and(|signal| signal.load(Ordering::Relaxed))
    }
}

pub fn limits(inferred: u64, rounds: u32, matches: u64) -> RunLimits {
    RunLimits::new(
        NonZeroU32::new(rounds).unwrap(),
        NonZeroU64::new(inferred).unwrap(),
        NonZeroU64::new(matches).unwrap(),
    )
}

impl Rdf12WitnessStore for Store {
    async fn resolve_existential_blank(&mut self, id: Rdf12ExistentialAxiomId) -> io::Result<u64> {
        if let Some(key) = self.witnesses.get(&id) {
            return Ok(*key);
        }
        assert!(self.witness_scope < 16, "bounded fixture scope exhausted");
        let blank = match id {
            // Selected-datatype witnesses use their own key range.
            Rdf12ExistentialAxiomId::SelectedRdfD1a(datatype) => {
                5000 + 64 * self.witness_scope + datatype.index() as u64
            }
            // Region witnesses are numbered in allocation order.
            Rdf12ExistentialAxiomId::SelectedIntersection(_) => {
                7000 + 128 * self.witness_scope + self.witnesses.len() as u64
            }
            _ => {
                let index = Rdf12ExistentialAxiomId::ALL
                    .iter()
                    .position(|candidate| *candidate == id)
                    .unwrap() as u64;
                100 + 4 * self.witness_scope + index
            }
        };
        // bounded: four default witnesses, one per selectable datatype and one
        // per profile region of the finite catalogue.
        assert!(self.witnesses.len() < 128);
        self.witnesses.insert(id, blank);
        Ok(blank)
    }
}

impl Rdf12TripleTermStore for Store {
    async fn resolve_triple_term(&mut self, triple: Triple) -> io::Result<u64> {
        if let Some(key) = self.constructed.get(&triple) {
            return Ok(*key);
        }
        let depth = triple
            .iter()
            .map(|key| self.term_depths.get(key).copied().unwrap_or(0))
            .max()
            .unwrap()
            + 1;
        if depth > 4 {
            return Err(io::Error::other(
                "substituted triple-term nesting limit exceeded",
            ));
        }
        assert!(self.constructed.len() < 1024);
        assert!(self.term_depths.len() < 1024);
        // The bounded constructor range stays disjoint from fixture IRI IDs 1000..1256.
        let key = 10_000 + self.constructed.len() as u64;
        self.constructed.insert(triple, key);
        self.term_depths.insert(key, depth);
        Ok(key)
    }
}
