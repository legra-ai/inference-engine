//! One graph of the scratch store, as the reasoner reads and extends it.
use super::{
    id::{Id, TermClass},
    store::{
        AsView, Base, Derivation, Equated, Graph, Handle, Intersected, PatternCursor, Shared,
        Typing, View,
    },
    work::Work,
};
use crate::reasoning::{
    Cardinality, Conclusions, EqualityRound, Inference, ListRound, LiteralTyping, MalformedList,
    NegationCheck, OverturnedNegation, PairRound, ReasoningStore, Roots, RoundStep, RuleConstant,
    RuleProgram, RuleRound, TripleCursor, TripleSource,
};
use std::{
    hash::{BuildHasher, BuildHasherDefault, DefaultHasher},
    io,
    sync::Arc,
};

pub(crate) struct Store {
    pub storage: Handle,
    pub graph: Graph,
    pub work: Arc<Work>,
    stored: StoredTriples,
    /// New triples not yet reported to the reasoner.
    novel: u64,
    /// The round that the store evaluates itself.
    derivation: Option<Derivation>,
    /// The step in which it makes terms equal.
    equated: Option<Equated>,
    /// What members of lists have in common, though they must not.
    shared: Option<Shared>,
    /// Rows that were examined for lists, until the reasoner knows.
    listed: Option<u64>,
}
impl Store {
    pub fn new(storage: Handle, graph: Graph) -> Self {
        Self {
            work: storage.work().clone(),
            storage,
            graph,
            stored: StoredTriples::new(),
            novel: 0,
            derivation: None,
            equated: None,
            shared: None,
            listed: None,
        }
    }
    fn at(&self, view: View) -> Snapshot {
        Snapshot {
            storage: self.storage.clone(),
            view,
            work: self.work.clone(),
        }
    }
    /// Add the rows of the closed empty graph. The result has only those.
    pub async fn start_from(&mut self, base: &Base) -> io::Result<Snapshot> {
        // Rows that were reported as new must be stored before the base has them.
        self.novel += self.graph.settle().await?;
        let view = self.graph.start_from(base).await?;
        Ok(self.at(view))
    }
}

/// Some triples that the graph is known to hold.
///
/// Rules derive the same fact many times, often in a row. Triples are never
/// removed, so remembering a stored one is always right, and forgetting one only
/// costs a lookup.
struct StoredTriples {
    // bounded: MOST triples; a new one replaces the one in its slot.
    slots: Box<[Option<[Id; 3]>]>,
    /// Triples added since the table has this size.
    added: usize,
    hasher: BuildHasherDefault<DefaultHasher>,
}
impl StoredTriples {
    /// Most graphs of a large collection are small.
    const FIRST: usize = 1 << 8;
    const MOST: usize = 1 << 18;
    fn new() -> Self {
        Self {
            slots: vec![None; Self::FIRST].into(),
            added: 0,
            hasher: BuildHasherDefault::default(),
        }
    }
    fn slot(&self, triple: &[Id; 3]) -> usize {
        self.hasher.hash_one(triple) as usize % self.slots.len()
    }
    fn contains(&self, triple: &[Id; 3]) -> bool {
        self.slots[self.slot(triple)] == Some(*triple)
    }
    fn add(&mut self, triple: [Id; 3]) {
        if self.added == self.slots.len() && self.added < Self::MOST {
            self.grow();
        }
        self.added += 1;
        let slot = self.slot(&triple);
        self.slots[slot] = Some(triple);
    }
    fn grow(&mut self) {
        let larger = vec![None; 4 * self.slots.len()].into();
        let smaller = std::mem::replace(&mut self.slots, larger);
        self.added = 0;
        for triple in smaller.into_iter().flatten() {
            self.add(triple);
        }
    }
}

/// The rows that a graph had when the snapshot was taken.
pub(crate) struct Snapshot {
    storage: Handle,
    view: View,
    work: Arc<Work>,
}
impl Snapshot {
    fn cursor(&self, source: PatternCursor, roots: Option<Roots>) -> io::Result<Cursor> {
        self.work.step()?;
        Ok(Cursor {
            source,
            ended: false,
            roots,
            rows: Vec::new(),
            next: 0,
            work: self.work.clone(),
        })
    }
}
impl AsView for Snapshot {
    fn as_view(&self) -> &View {
        &self.view
    }
}
pub(crate) struct Cursor {
    source: PatternCursor,
    /// Whether every row was read.
    ended: bool,
    /// Which rows to pass on, if not all.
    roots: Option<Roots>,
    // bounded: the rows of one block.
    rows: Vec<[Id; 3]>,
    next: usize,
    work: Arc<Work>,
}
impl ReasoningStore for Store {
    type Term = Id;
    type Error = io::Error;
    type Snapshot = Snapshot;
    async fn resolve_iri(&mut self, iri: &str) -> io::Result<Id> {
        self.work.step()?;
        let term = self.storage.resolve_iri(iri).await?;
        self.graph.representative(term).await
    }
    async fn resolve_constant(&mut self, constant: &RuleConstant) -> io::Result<Option<Id>> {
        if let RuleConstant::Iri(iri) = constant {
            return self.resolve_iri(iri.as_str()).await.map(Some);
        }
        Ok(match self.storage.named(constant) {
            Some(term) => Some(self.graph.representative(term).await?),
            None => None,
        })
    }
    async fn snapshot(&mut self) -> io::Result<Snapshot> {
        self.work.step()?;
        let (view, novel) = self.graph.view().await?;
        self.novel += novel;
        Ok(self.at(view))
    }
    async fn contains(&mut self, triple: &[Id; 3]) -> io::Result<bool> {
        if self.stored.contains(triple) {
            return Ok(true);
        }
        self.work.step()?;
        let stored = self.graph.contains(*triple).await?;
        if stored {
            self.stored.add(*triple);
        }
        Ok(stored)
    }
    // The scratch store is private and removed at the end, and the command has no
    // way to ask for an explanation, so it does not keep the evidence.
    async fn insert_inferred(&mut self, inference: Inference<Id>) -> io::Result<bool> {
        if self.stored.contains(&inference.triple) {
            return Ok(false);
        }
        self.work.step()?;
        self.graph.tell_data(&inference.evidence);
        let (new, others) = self.graph.insert(inference.triple).await?;
        self.novel += others;
        self.stored.add(inference.triple);
        Ok(new)
    }
    async fn stage(&mut self, inference: Inference<Id>) -> io::Result<u64> {
        // A draft also keeps conclusions that the graph has already.
        if self.graph.keeps_all() || !self.stored.contains(&inference.triple) {
            self.work.step()?;
            self.graph.tell_data(&inference.evidence);
            self.novel += self.graph.offer(inference.triple).await?;
            self.stored.add(inference.triple);
        }
        Ok(std::mem::take(&mut self.novel))
    }
    async fn settle(&mut self) -> io::Result<u64> {
        self.novel += self.graph.settle().await?;
        Ok(std::mem::take(&mut self.novel))
    }
    async fn begin_round(&mut self, round: RuleRound<'_, Snapshot>) -> io::Result<bool> {
        self.derivation = Some(self.graph.derive(&round).await?);
        Ok(true)
    }
    async fn begin_equality(&mut self, round: EqualityRound<'_, Snapshot>) -> io::Result<bool> {
        if !self.storage.has_equality() {
            return Ok(false);
        }
        let mut equated = Box::pin(self.graph.equate(&round)).await?;
        self.novel += std::mem::take(&mut equated.novel);
        // Triples with other terms are gone.
        self.stored = StoredTriples::new();
        self.equated = Some(equated);
        Ok(true)
    }
    async fn begin_pairs(&mut self, round: PairRound<'_, Snapshot>) -> io::Result<bool> {
        self.shared = Some(Box::pin(self.graph.compare_members(&round)).await?);
        Ok(true)
    }
    async fn begin_lists(
        &mut self,
        round: ListRound<'_, Snapshot>,
    ) -> io::Result<Option<Vec<usize>>> {
        let Intersected {
            novel,
            matches,
            left,
        } = Box::pin(self.graph.intersect(&round)).await?;
        self.novel += novel;
        self.listed = Some(matches);
        Ok(Some(left))
    }
    async fn find_subclasses(&mut self, program: &RuleProgram) -> io::Result<bool> {
        self.work.step()?;
        self.novel += self.graph.settle().await?;
        Box::pin(self.graph.find_subclasses(program)).await
    }
    fn found_paths(&mut self) -> bool {
        self.graph.found_paths()
    }
    async fn evaluate_queries(&mut self, program: &RuleProgram) -> io::Result<()> {
        self.work.step()?;
        self.novel += self.graph.settle().await?;
        Box::pin(self.graph.evaluate_queries(program)).await
    }
    fn record_conclusions(&mut self, conclusions: Option<Conclusions>) {
        self.graph.record(conclusions);
        if self.graph.is_draft() {
            self.storage
                .find_in_draft(conclusions == Some(Conclusions::Lasting));
        }
    }
    async fn refuse_conclusion(&mut self, triple: &[Id; 3]) -> io::Result<()> {
        self.graph.refuse(*triple).await
    }
    async fn cardinality(&mut self, literal: &Id) -> io::Result<Cardinality> {
        self.work.step()?;
        self.storage.cardinality(*literal).await
    }
    async fn malformed_list(
        &mut self,
        statement: [Id; 3],
        reason: MalformedList,
    ) -> io::Result<()> {
        self.graph.leave_out_list(statement, reason).await
    }
    async fn find_overturned(
        &mut self,
        check: NegationCheck<'_, Snapshot>,
    ) -> io::Result<Option<OverturnedNegation<Id>>> {
        self.graph.find_overturned(&check).await
    }
    async fn overturned(&mut self, negation: OverturnedNegation<Id>) -> io::Result<()> {
        self.storage.keep_overturned(negation);
        Ok(())
    }
    async fn next_step(&mut self) -> io::Result<RoundStep<Id>> {
        if let Some(equated) = &mut self.equated {
            let step = equated.next().await?;
            if let RoundStep::Done { matches } = step {
                self.equated = None;
                self.work.steps(matches)?;
            }
            return Ok(step);
        }
        if let Some(shared) = &mut self.shared {
            let step = shared.next().await?;
            if let RoundStep::Done { matches } = step {
                self.shared = None;
                self.work.steps(matches)?;
            }
            return Ok(step);
        }
        if let Some(matches) = self.listed.take() {
            self.work.steps(matches)?;
            return Ok(RoundStep::Done { matches });
        }
        let derivation = self.derivation.as_mut();
        let derivation = derivation.ok_or_else(|| io::Error::other("no round is active"))?;
        match self.graph.advance(derivation).await? {
            Ok(inference) => Ok(RoundStep::Review(inference)),
            Err([novel, matches]) => {
                // The workers have counted them.
                self.derivation = None;
                self.novel += novel;
                Ok(RoundStep::Done { matches })
            }
        }
    }
    async fn type_literals(
        &mut self,
        typing: LiteralTyping<'_, Snapshot>,
    ) -> io::Result<Option<u64>> {
        self.work.step()?;
        let wanted = Typing {
            rdf_type: typing.rdf_type,
            classes: typing.classes,
            tolerant: typing.tolerant,
        };
        self.novel += self.graph.settle().await?;
        self.graph.type_literals(&typing.source.view, wanted).await
    }
    fn is_cancelled(&self) -> bool {
        false
    }
}
impl TripleSource for Snapshot {
    type Term = Id;
    type Error = io::Error;
    type Cursor = Cursor;
    async fn scan(&self, pattern: [Option<Id>; 3]) -> io::Result<Cursor> {
        self.cursor(self.view.scan(&self.storage, pattern), None)
    }
    async fn scan_again(&self, previous: Cursor, pattern: [Option<Id>; 3]) -> io::Result<Cursor> {
        let source = self.view.scan_again(previous.source, pattern).await?;
        self.cursor(source, None)
    }
    async fn scan_added(
        &self,
        earlier: &Self,
        pattern: [Option<Id>; 3],
    ) -> io::Result<Option<Cursor>> {
        let added = self.view.scan_added(&self.storage, &earlier.view, pattern);
        self.cursor(added, None).map(Some)
    }
    async fn scan_roots(&self, roots: Roots) -> io::Result<Option<Cursor>> {
        let all = self.view.scan(&self.storage, [None; 3]);
        let mut rows = self.cursor(all, Some(roots))?;
        if !self.storage.may_have(roots) {
            rows.ended = true;
        }
        Ok(Some(rows))
    }
}
impl Roots {
    /// Whether a phase needs a row with this term. The terms in a triple term are not
    /// looked at.
    pub(crate) fn include(self, term: Id) -> bool {
        match term.class() {
            TermClass::Triple => true,
            TermClass::ContainerIri => self == Self::ContainerProperties,
            TermClass::UncertainLiteral(_) => self == Self::UncertainLiterals,
            _ => false,
        }
    }
}
impl TripleCursor for Cursor {
    type Term = Id;
    type Error = io::Error;
    async fn next(&mut self) -> io::Result<Option<[Id; 3]>> {
        self.work.step()?;
        while self.next == self.rows.len() {
            self.next = 0;
            if self.ended {
                return Ok(None);
            }
            if !self.source.next(&mut self.rows).await? {
                self.ended = true;
                self.rows.clear();
            }
            if let Some(roots) = self.roots {
                let needed = |row: &[Id; 3]| row.iter().any(|term| roots.include(*term));
                self.rows.retain(needed);
            }
        }
        self.next += 1;
        Ok(Some(self.rows[self.next - 1]))
    }
}

#[cfg(test)]
mod tests;
