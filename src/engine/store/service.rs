//! The scratch store of one run.
use super::{
    Budget, Env,
    axioms::Axioms,
    batch::Batch,
    disk::Disk,
    drafts::{Failed, KnownChecks},
    emit::{Emission, Emitted, Statement},
    equality::{CombinedCounts, Identity, Ranks, Spelled},
    findings::{FindingRow, FindingRun, FoundSoFar},
    lexicon::Lexicon,
    load::Loaded,
    named::Named,
    overturned::OverturnedSession,
    owl_uses::OwlUseSession,
    results::{FindingReader, Results},
    rule_queries::KnownQueries,
    subclasses::KnownSubclasses,
    term::EncodedTerm,
    validation::KnownConditions,
};
use crate::engine::{
    Delivery, Limit, Settings,
    choice::{Emit, SameAs},
    delivery::Written,
    finding::Finding,
    id::Id,
    rdf::TermSyntax,
    unused::OwlReading,
};
use crate::reasoning::{OverturnedNegation, Roots, RuleSelection};
use sort_governor::{ColumnRow, ColumnRun};
use std::{
    hash::{BuildHasher as _, RandomState},
    io,
    sync::{
        Arc, Mutex as StdMutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::{Mutex, OnceCell};

pub(super) struct Shared {
    pub env: Arc<Env>,
    pub lexicon: Lexicon,
    /// A random number, for what no other run may make.
    pub number: u128,
    emit: Emit,
    delivery: Arc<dyn Delivery>,
    /// Complete before any graph of the input is closed.
    axioms: StdMutex<Arc<Axioms>>,
    totals: StdMutex<Totals>,
    max_inferred: u64,
    /// Whether inferred facts of a graph are written only once it is complete.
    holds_back: AtomicBool,
    /// How the output has equal terms, if equality is reasoned over.
    pub same_as: Option<SameAs>,
    /// Whether equal terms get representatives. Decided before a graph is handed out.
    pub equality: AtomicBool,
    ranks: OnceCell<Arc<Ranks>>,
    /// The literals with one value, if somebody can tell.
    spelled: StdMutex<Option<Arc<Spelled>>>,
    /// The terms of the rule files, if there are any.
    pub named: OnceLock<Named>,
    /// The classes that rules find in every graph.
    pub subclasses: OnceLock<KnownSubclasses>,
    /// What the nodes of some rules have to conform to.
    pub conditions: OnceLock<KnownConditions>,
    /// The queries that some rules have in place of premises.
    pub queries: OnceLock<KnownQueries>,
    /// How the checks of node expressions report a failure, if there are any.
    pub checks: OnceLock<KnownChecks>,
    /// The check that ended an evaluation.
    pub failed: StdMutex<Option<Failed>>,
    pub loaded: Mutex<Loaded>,
    pub findings: Mutex<FoundSoFar>,
    /// Whether what is found now is about a conclusion of a rule on a draft.
    pub finds_in_draft: AtomicBool,
    /// How many names were made equal, and why.
    pub combined: Mutex<CombinedCounts>,
    /// The rules of a run that reports problems.
    pub checked: Option<RuleSelection>,
    /// Which terms of OWL the rules read.
    pub reading: OnceLock<OwlReading>,
    /// The statements of OWL that the rules do not use.
    pub owl_uses: Mutex<OwlUseSession>,
    /// Whether a malformed list ends the run.
    pub strict: bool,
    /// The `NOT` that is wrong in the graph that was derived last.
    pub overturned: StdMutex<Option<OverturnedNegation<Id>>>,
    /// The graphs that have no conclusions of the rule files for such a reason.
    pub overturned_rules: Mutex<OverturnedSession>,
}
/// Rows of all graphs together.
#[derive(Default)]
pub(super) struct Totals {
    pub asserted: u64,
    pub inferred: u64,
    pub hidden: u64,
    pub written: Written,
}
impl Shared {
    /// Whether equal terms get representatives.
    pub fn equality(&self) -> bool {
        self.equality.load(Ordering::Relaxed)
    }
    /// Whether the output has every fact for each of the terms that are equal.
    pub fn expands(&self) -> bool {
        self.same_as == Some(SameAs::Expanded)
    }
    pub fn totals(&self) -> MutexGuard<'_, Totals> {
        self.totals.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn axioms(&self) -> Arc<Axioms> {
        let axioms = self.axioms.lock();
        axioms.unwrap_or_else(PoisonError::into_inner).clone()
    }
    pub fn learn(&self, axioms: Axioms) {
        let mut known = self.axioms.lock().unwrap_or_else(PoisonError::into_inner);
        *known = Arc::new(axioms);
    }
    /// Count new inferred rows, some of which are not shown.
    pub fn count_inferred(&self, rows: u64, hidden: u64) -> io::Result<()> {
        let mut totals = self.totals();
        totals.inferred += rows;
        totals.hidden += hidden;
        self.check(totals.inferred)
    }
    /// Whether a graph can have this many inferred rows that are not counted yet.
    pub fn check_inferred(&self, waiting: u64) -> io::Result<()> {
        self.check(self.totals().inferred.saturating_add(waiting))
    }
    fn check(&self, inferred: u64) -> io::Result<()> {
        if inferred > self.max_inferred {
            return Err(Limit::Inferred.into());
        }
        Ok(())
    }
    /// How inferred rows of a graph are written.
    pub fn inferred(&self, graph: Option<Id>) -> Emission {
        Emission {
            axioms: Some(self.axioms()),
            ..self.emission(self.emit, graph)
        }
    }
    /// How rows of the input are written when a graph is complete, if the output has
    /// them and they have to wait to learn which terms are equal.
    pub fn stated(&self, graph: Option<Id>) -> Option<Emission> {
        self.waits().then(|| self.emission(self.emit, graph))
    }
    /// Whether the output has any facts.
    pub fn writes_facts(&self) -> bool {
        self.emit.accepts(false) || self.emit.accepts(true)
    }
    /// Whether the output shows the input with one name of each class.
    pub fn compacts(&self) -> bool {
        self.same_as == Some(SameAs::Compact)
    }
    pub fn holds_back(&self) -> bool {
        self.holds_back.load(Ordering::Relaxed)
    }
    fn waits(&self) -> bool {
        self.compacts() && self.emit.accepts(false) && self.emit.accepts(true)
    }
    pub fn emitted(&self, emitted: &Emitted) {
        let mut totals = self.totals();
        totals.hidden += emitted.hidden;
        totals.written.add(emitted.written);
    }
    fn emission(&self, emit: Emit, graph: Option<Id>) -> Emission {
        Emission {
            env: self.env.clone(),
            texts: self.lexicon.texts().clone(),
            emit,
            delivery: self.delivery.clone(),
            graph,
            axioms: None,
        }
    }
    /// Write new rows of the input, if the output has such rows.
    pub async fn emit_asserted<R, const N: usize>(
        &self,
        run: &ColumnRun<R, N, Env>,
    ) -> io::Result<()>
    where
        R: ColumnRow<N> + Statement,
    {
        self.totals().asserted += run.rows();
        if !self.emit.accepts(false) || self.waits() {
            return Ok(());
        }
        let emitted = self.emission(self.emit, None).write(run);
        let written = emitted.await?.written;
        self.totals().written.add(written);
        Ok(())
    }
    /// Write new inferred rows of a graph, if the output has them, but for axioms.
    pub async fn emit_inferred<R, const N: usize>(
        &self,
        run: &ColumnRun<R, N, Env>,
        graph: Option<Id>,
    ) -> io::Result<()>
    where
        R: ColumnRow<N> + Statement,
    {
        let emission = self.inferred(graph);
        self.emitted(&emission.write(run).await?);
        Ok(())
    }
    /// Write rows whatever their origin.
    pub async fn publish<R, const N: usize>(
        &self,
        run: &ColumnRun<R, N, Env>,
        graph: Option<Id>,
    ) -> io::Result<()>
    where
        R: ColumnRow<N> + Statement,
    {
        let emission = self.emission(Emit::All, graph);
        let written = emission.write(run).await?.written;
        self.totals().written.add(written);
        Ok(())
    }
}

/// Access to the store, for any number of tasks.
#[derive(Clone)]
pub(crate) struct Handle(pub(super) Arc<Shared>);
impl Handle {
    /// The store of a run. `delivery` starts once the scratch folder is known to be usable.
    pub fn open(
        settings: Settings,
        delivery: impl FnOnce() -> io::Result<Arc<dyn Delivery>>,
    ) -> io::Result<Self> {
        let budget = Budget::new(settings.memory, settings.workers);
        let disk = Disk::new(settings.scratch, settings.max_scratch_bytes, &budget)?;
        let env = Arc::new(Env::new(budget, disk));
        let identity = Identity {
            policy: settings.numeric_identity,
            map: settings.datatypes,
        };
        let shared = Shared {
            lexicon: Lexicon::new(&env, settings.terms, identity),
            number: {
                let random = RandomState::new();
                let [high, low] = [0, 1].map(|half: u64| u128::from(random.hash_one(half)));
                (high << 64) | low
            },
            emit: settings.emit,
            delivery: delivery()?,
            axioms: StdMutex::new(Arc::new(Axioms::new(settings.hides_axioms))),
            totals: StdMutex::default(),
            max_inferred: settings.max_inferred,
            holds_back: AtomicBool::new(false),
            same_as: settings.same_as,
            equality: AtomicBool::new(settings.same_as.is_some()),
            ranks: OnceCell::new(),
            spelled: StdMutex::default(),
            named: OnceLock::new(),
            subclasses: OnceLock::new(),
            conditions: OnceLock::new(),
            queries: OnceLock::new(),
            checks: OnceLock::new(),
            failed: StdMutex::default(),
            loaded: Mutex::default(),
            findings: Mutex::new(FoundSoFar::new(&env)),
            finds_in_draft: AtomicBool::new(false),
            combined: Mutex::new(CombinedCounts::new(&env)),
            checked: settings.checked,
            reading: OnceLock::new(),
            owl_uses: Mutex::new(env.sort_few()),
            strict: settings.strict,
            overturned: StdMutex::default(),
            overturned_rules: Mutex::new(env.sort_few()),
            env,
        };
        Ok(Self(Arc::new(shared)))
    }
    /// The literals with one value, as far as somebody looked.
    pub(super) fn spelled(&self) -> Option<Arc<Spelled>> {
        let spelled = self.0.spelled.lock();
        spelled.unwrap_or_else(PoisonError::into_inner).clone()
    }
    pub(super) fn keep_values(&self, found: Arc<Spelled>) {
        let mut spelled = self
            .0
            .spelled
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *spelled = Some(found);
    }
    pub fn workers(&self) -> usize {
        self.0.env.budget.workers()
    }
    pub fn batch(&self) -> Batch {
        self.0.lexicon.batch()
    }
    pub async fn resolve(&self, term: EncodedTerm) -> io::Result<Id> {
        self.0.lexicon.resolve_one(&term).await
    }
    /// Which terms represent others. The names are looked up once.
    pub(super) async fn ranks(&self) -> io::Result<Arc<Ranks>> {
        let ranks = self.0.ranks.get_or_try_init(async || {
            // bounded: the names of RDF, RDFS and the mapped datatypes.
            let mut fixed = Vec::new();
            for name in Ranks::names(self.0.lexicon.identity().map) {
                fixed.push(self.resolve_iri(&name).await?);
            }
            Ok::<_, io::Error>(Arc::new(Ranks::new(
                fixed.into_iter(),
                self.0.lexicon.identity(),
            )))
        });
        ranks.await.cloned()
    }
    pub async fn resolve_iri(&self, iri: &str) -> io::Result<Id> {
        self.0.lexicon.resolve_iri(iri).await
    }
    /// Whether that is so. See [`Self::hold_back`].
    pub fn holds_back(&self) -> bool {
        self.0.holds_back()
    }
    /// Write the inferred facts of a graph only once it is complete. No graph was handed out.
    pub fn hold_back(&self) {
        self.0.holds_back.store(true, Ordering::Relaxed);
    }
    /// Whether the statements of the input are written after those that follow from them.
    pub fn waits(&self) -> bool {
        self.0.waits()
    }
    /// Whether equal terms get representatives.
    pub fn has_equality(&self) -> bool {
        self.0.equality()
    }
    /// Whether some graph can have rows that a phase needs.
    pub fn may_have(&self, roots: Roots) -> bool {
        self.0.lexicon.may_have(roots)
    }
    pub fn syntax(&self) -> &TermSyntax {
        self.0.lexicon.syntax()
    }
    pub async fn text(&self, id: Id) -> io::Result<String> {
        self.0.lexicon.text(id).await
    }
    pub async fn components(&self, id: Id) -> io::Result<[Id; 3]> {
        self.0.lexicon.components(id).await
    }
    /// Keep one finding, unless it is known.
    pub async fn report(&self, finding: &Finding) -> io::Result<()> {
        let mut found = self.0.findings.lock().await;
        let found = &mut *found;
        let session = match self.0.finds_in_draft.load(Ordering::Relaxed) {
            true => (found.of_drafts).get_or_insert_with(|| self.0.env.sort_few()),
            false => found.of_attempt.as_mut().unwrap_or(&mut found.all),
        };
        Ok(session.extend(&[FindingRow::from(finding)]).await?)
    }
    #[cfg(test)]
    pub fn lose_scratch(&self) {
        self.0.env.disk.lose();
    }

    /// Distinct statements that were read so far.
    pub fn asserted(&self) -> u64 {
        self.0.totals().asserted
    }
    /// Whether a statement of the input or a rule has this IRI.
    pub async fn has_iri(&self, iri: &str) -> io::Result<bool> {
        let lexicon = &self.0.lexicon;
        let mut batch = lexicon.batch();
        batch.encoded(&EncodedTerm::iri(iri)?)?;
        Ok(lexicon.known(batch).await?.iter().any(Option::is_some))
    }
    /// The findings since the last time, which then are not among those of the run.
    pub async fn new_findings(&self) -> io::Result<FindingReader> {
        Ok(FindingReader::new(&self.take_findings().await?, self))
    }
    async fn take_findings(&self) -> io::Result<FindingRun> {
        let mut findings = self.0.findings.lock().await;
        let findings = std::mem::replace(&mut findings.all, self.0.env.sort_few());
        Ok(findings.finish().await?)
    }
    /// What the run found. Everything is reasoned over.
    pub async fn finish(&self) -> io::Result<Results> {
        let shared = &self.0;
        let mut unused = shared.owl_uses.lock().await;
        let unused = std::mem::replace(&mut *unused, shared.env.sort_few());
        let mut overturned = shared.overturned_rules.lock().await;
        let overturned = std::mem::replace(&mut *overturned, shared.env.sort_few());
        Ok(Results {
            findings: self.take_findings().await?,
            unused: unused.finish().await?,
            overturned: overturned.finish().await?,
            storage: self.clone(),
        })
    }
}
