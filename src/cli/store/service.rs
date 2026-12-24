//! The scratch store of one run.
use super::{
    Env,
    axioms::Axioms,
    batch::Batch,
    disk::Disk,
    emit::{Emission, Emitted, Statement},
    equality::{CombinedCounts, Identity, Ranks, Spelled},
    findings::FindingRow,
    lexicon::Lexicon,
    lists::UnusedLists,
    load::Loaded,
    named::Named,
    owl_uses::{OwlUse, OwlUseSession},
    term::{EncodedTerm, Statistics},
    texts::TextReader,
    writer::Writer,
};
use crate::cli::{
    args::{Args, SameAs},
    finding::Finding,
    id::Id,
    metadata::Metadata,
    output::{Style, Written},
    profile::Rules,
    rdf::TermSyntax,
    unused::OwlReading,
};
use crate::reasoning::{OverturnedNegation, Roots, RuleSelection};
use sort_governor::{ColumnRow, ColumnRun, ColumnSession};
use std::{
    io,
    sync::{
        Arc, Mutex as StdMutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};
use tokio::sync::{Mutex, OnceCell};

/// The threads that write the outputs.
pub(in crate::cli) struct Service {
    threads: Vec<JoinHandle<()>>,
}
impl Service {
    pub fn start(args: &Args) -> io::Result<(Self, Handle)> {
        let budget = args.budget();
        let disk = Disk::new(
            args.scratch_dir.clone(),
            args.max_scratch_bytes.get(),
            &budget,
        )?;
        let env = Arc::new(Env::new(budget, disk));
        let scratch = args.scratch_dir.clone().unwrap_or_else(std::env::temp_dir);
        let (facts, thread) = Writer::start(args, args.facts(), &scratch)?;
        let mut threads = vec![thread];
        let metadata = match args.metadata_output.as_deref() {
            Some(path) => {
                let style = Style::metadata_file(args, path)?;
                let (writer, thread) = Writer::start(args, Some(path), &scratch)?;
                threads.push(thread);
                Some((style, writer))
            }
            None => None,
        };
        let shared = Shared {
            lexicon: Lexicon::new(&env, args.term_limits(), Identity::of(args)),
            style: Style::facts(args)?,
            facts,
            metadata,
            axioms: StdMutex::new(Arc::new(Axioms::new(args))),
            totals: StdMutex::default(),
            max_inferred: args.max_inferred.get(),
            same_as: args.rules().equality().then(|| args.same_as()),
            equality: AtomicBool::new(args.rules().equality()),
            ranks: OnceCell::new(),
            spelled: OnceLock::new(),
            named: OnceLock::new(),
            loaded: Mutex::default(),
            findings: Mutex::new(env.sort_few()),
            combined: Mutex::new(CombinedCounts::new(&env)),
            checked: Some(args.rules())
                .filter(Rules::checks)
                .map(|rules| rules.selection().clone()),
            reading: OnceLock::new(),
            owl_uses: Mutex::new(env.sort_few()),
            unused_lists: Mutex::new(UnusedLists::new(args.strict)),
            overturned: OnceLock::new(),
            env,
        };
        Ok((Self { threads }, Handle(Arc::new(shared))))
    }
    /// Wait until everything is written. Drop every handle first.
    pub fn join(self) -> io::Result<()> {
        for thread in self.threads {
            let ended = thread.join();
            ended.map_err(|_| io::Error::other("the output thread panicked"))?;
        }
        Ok(())
    }
}

pub(super) struct Shared {
    pub env: Arc<Env>,
    pub lexicon: Lexicon,
    style: Style,
    facts: Writer,
    /// A separate file for metadata.
    metadata: Option<(Style, Writer)>,
    /// Complete before any graph of the input is closed.
    axioms: StdMutex<Arc<Axioms>>,
    totals: StdMutex<Totals>,
    max_inferred: u64,
    /// How the output has equal terms, if equality is reasoned over.
    pub same_as: Option<SameAs>,
    /// Whether equal terms get representatives. Decided before a graph is handed out.
    pub equality: AtomicBool,
    ranks: OnceCell<Arc<Ranks>>,
    /// The literals with one value, if somebody can tell.
    pub spelled: OnceLock<Spelled>,
    /// The terms of the rule files, if there are any.
    pub named: OnceLock<Named>,
    pub loaded: Mutex<Loaded>,
    findings: Mutex<ColumnSession<FindingRow, { FindingRow::COLUMNS }, Env>>,
    /// How many names were made equal, and why.
    pub combined: Mutex<CombinedCounts>,
    /// The rules of a run that reports problems.
    pub checked: Option<RuleSelection>,
    /// Which terms of OWL the rules read.
    pub reading: OnceLock<OwlReading>,
    /// The statements of OWL that the rules do not use.
    pub owl_uses: Mutex<OwlUseSession>,
    pub unused_lists: Mutex<UnusedLists>,
    /// The `NOT` that ended the run.
    pub overturned: OnceLock<OverturnedNegation<Id>>,
}
/// Rows of all graphs together.
#[derive(Default)]
struct Totals {
    asserted: u64,
    inferred: u64,
    hidden: u64,
    written: Written,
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
    fn totals(&self) -> MutexGuard<'_, Totals> {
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
            return Err(io::Error::other("aggregate inferred tuple limit exceeded"));
        }
        Ok(())
    }
    /// How inferred rows of a graph are written, and where.
    pub fn inferred(&self, graph: Option<Id>) -> (Emission, &Writer) {
        let emission = Emission {
            axioms: Some(self.axioms()),
            ..self.emission(self.style, graph)
        };
        (emission, &self.facts)
    }
    /// How rows of the input are written when a graph is complete, if the output has
    /// them and they have to wait to learn which terms are equal.
    pub fn stated(&self, graph: Option<Id>) -> Option<Emission> {
        self.waits().then(|| self.emission(self.style, graph))
    }
    /// Whether the output has any facts.
    pub fn writes_facts(&self) -> bool {
        self.style.accepts(false) || self.style.accepts(true)
    }
    /// Whether the output shows the input with one name of each class.
    pub fn compacts(&self) -> bool {
        self.same_as == Some(SameAs::Compact)
    }
    fn waits(&self) -> bool {
        self.compacts() && self.style.accepts(false) && self.style.accepts(true)
    }
    pub fn emitted(&self, emitted: &Emitted) {
        let mut totals = self.totals();
        totals.hidden += emitted.hidden;
        totals.written.add(emitted.written);
    }
    fn emission(&self, style: Style, graph: Option<Id>) -> Emission {
        Emission {
            env: self.env.clone(),
            texts: self.lexicon.texts().clone(),
            style,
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
        if !self.style.accepts(false) || self.waits() {
            return Ok(());
        }
        let emitted = self.emission(self.style, None).write(run, &self.facts);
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
        let (emission, writer) = self.inferred(graph);
        self.emitted(&emission.write(run, writer).await?);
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
        let emission = self.emission(self.style.for_everything(), graph);
        let written = emission.write(run, &self.facts).await?.written;
        self.totals().written.add(written);
        Ok(())
    }
}

/// Access to the store, for any number of tasks.
#[derive(Clone)]
pub(in crate::cli) struct Handle(pub(super) Arc<Shared>);
impl Handle {
    /// Completes with the reason when the output stops by itself.
    pub async fn stopped(&self) -> io::Error {
        self.0.facts.stopped().await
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
        let mut findings = self.0.findings.lock().await;
        findings.extend(&[FindingRow::from(finding)]).await?;
        Ok(())
    }
    #[cfg(test)]
    pub fn lose_scratch(&self) {
        self.0.env.disk.lose();
    }

    /// Write the metadata, if any, and complete the output.
    pub async fn finish(&self, metadata: Option<Metadata>) -> io::Result<Statistics> {
        let shared = &self.0;
        let mut findings = shared.findings.lock().await;
        let findings = std::mem::replace(&mut *findings, shared.env.sort_few());
        let findings = findings.finish().await?;
        let mut unused = shared.owl_uses.lock().await;
        let unused = std::mem::replace(&mut *unused, shared.env.sort_few());
        let unused = unused.finish().await?;
        if let Some(metadata) = metadata {
            let (style, writer) = match &shared.metadata {
                Some((style, writer)) => (*style, writer),
                None => (shared.style, &shared.facts),
            };
            let texts = shared.lexicon.texts();
            let written = super::findings::Description {
                style,
                writer,
                texts,
            };
            let written = written.write(&metadata, &findings, &unused).await?;
            shared.totals().written.add(written);
        }
        if let Some((_, writer)) = &shared.metadata {
            writer.finish().await?;
        }
        shared.facts.finish().await?;
        let (counts, first_findings) = FindingRow::overview(&findings).await?;
        let texts = TextReader::new(shared.lexicon.texts());
        let unused = OwlUse::overview(&unused, texts).await?;
        let totals = shared.totals();
        Ok(Statistics {
            asserted: totals.asserted,
            inferred: totals.inferred - totals.hidden,
            hidden: totals.hidden,
            emitted: totals.written.facts,
            omitted: totals.written.omitted,
            metadata: totals.written.metadata,
            findings: counts,
            first_findings,
            unused,
            scratch: shared.env.disk.peak(),
        })
    }
}
