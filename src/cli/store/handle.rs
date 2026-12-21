//! The scratch store of one run.
use super::{
    Env, Times,
    axioms::Axioms,
    batch::Batch,
    derive::{Derivation, Event, Rule},
    dictionary::Dictionary,
    disk::Disk,
    emit::Emission,
    key::{Key, KeyRange, Order},
    relation::{PatternCursor, Relation, View},
    run::{Run, RunCursor},
    schema::SchemaFirst,
    sort::Sorter,
    term::{EncodedTerm, Statistics},
    texts::TextReader,
    writer::Writer,
};
use crate::{
    cli::{
        args::Args,
        datatypes::Mentions,
        finding::{Finding, FindingCounts},
        id::{GraphId, Id, TermClass},
        metadata::{Metadata, Report, Statements},
        output::{Output, Style, Written},
    },
    reasoning::{Inference, bulk::RuleRound},
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    io,
    ops::Bound,
    str::FromStr,
    sync::Arc,
    thread::JoinHandle,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, mpsc};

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
        let env = Arc::new(Env {
            budget,
            disk: Arc::new(disk),
            times: Times::default(),
        });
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
            dictionary: Arc::new(Dictionary::new(&env)),
            style: Style::facts(args)?,
            facts,
            metadata,
            state: Mutex::new(State::new(args)),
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

struct Shared {
    env: Arc<Env>,
    dictionary: Arc<Dictionary>,
    style: Style,
    facts: Writer,
    /// A separate file for metadata.
    metadata: Option<(Style, Writer)>,
    state: Mutex<State>,
}
#[derive(Default)]
struct Graph {
    relation: Relation,
    mentions: Mentions,
    /// Whether the input has statements in it.
    asserted: bool,
    /// Input rows that are not in the relation yet.
    // bounded: together with those of other graphs by `State::load_limit`.
    loading: Vec<Key>,
}
struct State {
    graphs: BTreeMap<GraphId, Graph>,
    loading: usize,
    /// Rows to collect before the next run of input rows. It grows, so that the
    /// first output comes early and large inputs make few runs.
    load_limit: usize,
    asserted: u64,
    inferred: u64,
    max_inferred: u64,
    hidden: u64,
    written: Written,
    axioms: Arc<Axioms>,
    mentioned: Mentions,
    // bounded: grows with the errors in the data, 80 bytes each.
    findings: BTreeSet<Finding>,
    counts: FindingCounts,
    // bounded: COMPONENTS entries.
    components: HashMap<Id, [Id; 3]>,
}
const COMPONENTS: usize = 64 * 1024;
const FIRST_LOAD: usize = 16 * 1024;

impl State {
    fn new(args: &Args) -> Self {
        Self {
            graphs: BTreeMap::new(),
            loading: 0,
            load_limit: FIRST_LOAD,
            asserted: 0,
            inferred: 0,
            max_inferred: args.max_inferred.get(),
            hidden: 0,
            written: Written::default(),
            axioms: Arc::new(Axioms::new(args)),
            mentioned: Mentions::default(),
            findings: BTreeSet::new(),
            counts: FindingCounts::default(),
            components: HashMap::new(),
        }
    }
    fn relation(&mut self, graph: GraphId) -> &mut Relation {
        &mut self.graphs.entry(graph).or_default().relation
    }
}

/// Access to the store, for any number of tasks.
#[derive(Clone)]
pub(in crate::cli) struct Handle(Arc<Shared>);
impl Handle {
    /// Completes with the reason when the output stops by itself.
    pub async fn stopped(&self) -> io::Error {
        self.0.facts.stopped().await
    }
    /// Whether to close the schema before the data. For the measurements.
    pub fn closes_schema_first(&self) -> bool {
        std::env::var_os("IE_EXPERIMENT_SCHEMA_FIRST").is_some()
    }
    pub fn workers(&self) -> usize {
        self.0.env.budget.workers()
    }
    pub fn batch(&self) -> Batch {
        Batch::new(self.0.dictionary.hasher())
    }

    /// Store parsed statements in the order in which they arrive.
    pub async fn load(
        &self,
        mut batches: mpsc::Receiver<tokio::task::JoinHandle<Batch>>,
    ) -> anyhow::Result<()> {
        /// How long rows wait for more input before they are written.
        const PATIENCE: Duration = Duration::from_millis(20);
        let started = Instant::now();
        // bounded: `Budget::group_bytes`, or one batch.
        let (mut group, mut group_bytes, mut group_terms) = (Vec::new(), 0, 0);
        let mut state = self.0.state.lock().await;
        loop {
            let next = async {
                match batches.recv().await {
                    Some(batch) => batch.await.map(Some).map_err(io::Error::other),
                    None => Ok(None),
                }
            };
            let mut next = std::pin::pin!(next);
            let batch = if state.loading == 0 {
                next.await?
            } else {
                tokio::select! {
                    batch = &mut next => batch?,
                    () = tokio::time::sleep(PATIENCE) => {
                        self.store_loaded(&mut state).await?;
                        next.await?
                    }
                }
            };
            let Some(mut batch) = batch else { break };
            let failure = batch.failure.take();
            group_bytes += batch.bytes();
            group_terms += batch.len();
            group.push(batch.seal());
            // With terms on disk, many batches share one pass over the known terms.
            let dictionary = &self.0.dictionary;
            if failure.is_none()
                && dictionary.is_external()
                && group_bytes < self.0.env.budget.group_bytes()
                && group_terms < dictionary.group_terms() / 2
            {
                continue;
            }
            (group_bytes, group_terms) = (0, 0);
            self.collect(&mut state, &mut group).await?;
            if failure.is_some() || state.loading >= state.load_limit {
                let largest = self.0.env.budget.sorted_rows() * self.workers();
                state.load_limit = (state.load_limit * 2).min(largest);
                self.store_loaded(&mut state).await?;
            }
            if let Some(error) = failure {
                return Err(error);
            }
        }
        self.collect(&mut state, &mut group).await?;
        self.store_loaded(&mut state).await?;
        Times::add(&self.0.env.times.load, started);
        Ok(())
    }
    async fn collect(&self, state: &mut State, batches: &mut Vec<Arc<Batch>>) -> io::Result<()> {
        let resolved = self.0.dictionary.resolve(batches).await?;
        for (batch, ids) in batches.drain(..).zip(resolved) {
            self.take(state, &batch, &ids)?;
        }
        Ok(())
    }
    fn take(&self, state: &mut State, batch: &Batch, ids: &[Id]) -> io::Result<()> {
        state.loading += batch.rows.len();
        // Statements of one graph usually come together.
        for rows in batch.rows.chunk_by(|a, b| a.graph == b.graph) {
            let graph = rows[0].graph.map(|name| ids[name as usize]);
            let graph = graph.map_or(GraphId::DEFAULT, GraphId::named);
            let graph = state.graphs.entry(graph).or_default();
            graph.asserted = true;
            let mentions = batch.mentions(rows);
            graph.mentions = graph.mentions.with(mentions);
            state.mentioned = state.mentioned.with(mentions);
            for row in rows {
                let triple = row.triple.map(|index| ids[index as usize]);
                graph.loading.push(Key::new(Order::Pos, triple));
            }
        }
        Ok(())
    }
    /// Move the collected rows to the relations, and write the new ones.
    async fn store_loaded(&self, state: &mut State) -> io::Result<()> {
        let env = &self.0.env;
        state.loading = 0;
        let mut runs = Vec::new();
        for (name, graph) in &mut state.graphs {
            if graph.loading.is_empty() {
                continue;
            }
            let rows = std::mem::take(&mut graph.loading);
            let run = Sorter::sort_all(env, rows, &graph.relation.runs()).await?;
            let run = Arc::new(run);
            state.asserted += run.rows;
            if !run.is_empty() {
                graph.relation.push(run.clone());
                graph.relation.compact(env).await?;
                runs.push((*name, run));
            }
        }
        for (graph, run) in runs {
            self.emit(state, graph, run, false).await?;
        }
        Ok(())
    }

    /// Write the rows of a run, if the output has such rows.
    async fn emit(
        &self,
        state: &mut State,
        graph: GraphId,
        run: Arc<Run>,
        inferred: bool,
    ) -> io::Result<()> {
        if !self.0.style.accepts(inferred) && !inferred {
            return Ok(());
        }
        let emission = Emission {
            env: self.0.env.clone(),
            texts: self.0.dictionary.texts.clone(),
            style: self.0.style,
            graph,
            run,
            // The axioms are complete before any other graph is closed.
            axioms: inferred.then(|| state.axioms.clone()),
        };
        let started = Instant::now();
        let (written, hidden) = emission.write(&self.0.facts).await?;
        Times::add(&self.0.env.times.emit, started);
        state.written.add(written);
        state.hidden += hidden;
        Ok(())
    }
    /// Take in new inferred rows of one graph, which no run of it has.
    async fn infer(&self, state: &mut State, graph: GraphId, run: Run) -> io::Result<()> {
        if run.is_empty() {
            return Ok(());
        }
        let env = &self.0.env;
        let run = Arc::new(run);
        state.inferred += run.rows;
        if state.inferred > state.max_inferred {
            return Err(io::Error::other("aggregate inferred tuple limit exceeded"));
        }
        let relation = state.relation(graph);
        relation.push(run.clone());
        relation.compact(env).await?;
        if graph != GraphId::EMPTY {
            return self.emit(state, graph, run, true).await;
        }
        state.hidden += run.rows;
        let mut rows = RunCursor::new(run, KeyRange::ALL);
        let axioms = Arc::make_mut(&mut state.axioms);
        while let Some(keys) = rows.next().await? {
            for key in keys {
                axioms.learn(key.triple(Order::Pos))?;
            }
        }
        Ok(())
    }
    /// Store the rows that wait, and return how many are new since the last time.
    async fn settle_graph(&self, state: &mut State, graph: GraphId) -> io::Result<u64> {
        let (run, reported) = state.relation(graph).gather(&self.0.env).await?;
        let rows = run.rows;
        self.infer(state, graph, run).await?;
        Ok(rows - reported)
    }
    pub async fn settle(&self, graph: GraphId) -> io::Result<u64> {
        let mut state = self.0.state.lock().await;
        self.settle_graph(&mut state, graph).await
    }
    /// Add an inferred row without asking whether it is new. The result counts new
    /// rows, of this call or earlier ones.
    pub async fn offer(&self, graph: GraphId, triple: [Id; 3]) -> io::Result<u64> {
        let mut state = self.0.state.lock().await;
        let waiting = state.relation(graph).wait(Key::new(Order::Pos, triple));
        if waiting < Relation::waiting_limit(&self.0.env) {
            return Ok(0);
        }
        self.settle_graph(&mut state, graph).await
    }
    /// Add an inferred row, and answer whether it is new.
    pub async fn insert(&self, graph: GraphId, triple: [Id; 3]) -> io::Result<bool> {
        let key = Key::new(Order::Pos, triple);
        let mut state = self.0.state.lock().await;
        let relation = state.relation(graph);
        if relation.contains(key).await? {
            return Ok(false);
        }
        relation.report();
        if relation.wait(key) >= Relation::waiting_limit(&self.0.env) {
            self.settle_graph(&mut state, graph).await?;
        }
        Ok(true)
    }
    pub async fn contains(&self, graph: GraphId, triple: [Id; 3]) -> io::Result<bool> {
        let mut state = self.0.state.lock().await;
        let key = Key::new(Order::Pos, triple);
        state.relation(graph).contains(key).await
    }
    /// The rows of a graph now, and how many of them are new since the last count.
    pub async fn view(&self, graph: GraphId) -> io::Result<(View, u64)> {
        let mut state = self.0.state.lock().await;
        let novel = self.settle_graph(&mut state, graph).await?;
        Ok((state.relation(graph).view(), novel))
    }
    pub fn scan(&self, runs: Vec<Arc<Run>>, pattern: [Option<Id>; 3]) -> PatternCursor {
        PatternCursor::new(&self.0.env, runs, pattern)
    }
    /// Start to apply rules to a view on every worker.
    pub fn derive(&self, round: &RuleRound<'_, impl AsView>, earlier: Option<&View>) -> Derivation {
        // bounded: the executable rules.
        let rules: Vec<_> = round.clauses.iter().map(Rule::compiled).collect();
        Derivation::start(
            &self.0.env,
            &rules,
            round.view.as_view(),
            earlier,
            round.hidden.clone(),
            round.review.clone(),
        )
    }
    /// Start one pass over a view.
    pub fn derive_with(
        &self,
        passes: &SchemaFirst,
        rules: &[Rule],
        view: &View,
        earlier: Option<&View>,
    ) -> Derivation {
        let (hidden, review) = (passes.hidden.clone(), passes.review.clone());
        Derivation::start(&self.0.env, rules, view, earlier, hidden, review)
    }
    /// The next tuple to review, or the number of new rows and of examined ones.
    pub async fn advance(
        &self,
        graph: GraphId,
        derivation: &mut Derivation,
    ) -> io::Result<Result<Inference<Id>, [u64; 2]>> {
        let started = Instant::now();
        let event = derivation.next().await?;
        Times::add(&self.0.env.times.derive, started);
        match event {
            Event::Review(inference) => Ok(Ok(inference)),
            Event::Done(run, matches) => {
                let rows = run.rows;
                let mut state = self.0.state.lock().await;
                self.infer(&mut state, graph, run).await?;
                Ok(Err([rows, matches]))
            }
        }
    }

    pub async fn resolve(&self, term: EncodedTerm) -> io::Result<Id> {
        let mut batch = self.batch();
        batch.encoded(&term)?;
        // The lock is for the order of new terms, too.
        let _state = self.0.state.lock().await;
        let ids = self.0.dictionary.resolve(&[batch.seal()]).await?;
        Ok(ids[0][0])
    }
    pub async fn text(&self, id: Id) -> io::Result<String> {
        let mut reader = TextReader::new(&self.0.dictionary.texts);
        reader.get(id).await.map(str::to_owned)
    }
    /// The components of a triple term, as dictionary entries of their own.
    pub async fn components(&self, id: Id) -> io::Result<[Id; 3]> {
        if let Some(known) = self.0.state.lock().await.components.get(&id) {
            return Ok(*known);
        }
        let malformed = || io::Error::other("scratch triple term is malformed");
        if id.class() != TermClass::Triple {
            return Err(malformed());
        }
        let text = self.text(id).await?;
        let oxrdf::Term::Triple(triple) = oxrdf::Term::from_str(&text).map_err(io::Error::other)?
        else {
            return Err(malformed());
        };
        let terms: [oxrdf::Term; 3] = [
            triple.subject.into(),
            triple.predicate.into(),
            triple.object,
        ];
        let mut components = [Id::MIN; 3];
        for (component, term) in components.iter_mut().zip(terms) {
            // bounded: one component, shorter than its capped triple term.
            *component = self.resolve(EncodedTerm::new(&term, text.len())?).await?;
        }
        let known = &mut self.0.state.lock().await.components;
        if known.len() == COMPONENTS {
            known.clear();
        }
        known.insert(id, components);
        Ok(components)
    }
    /// The datatypes that one graph mentions, or all graphs together.
    pub async fn mentions(&self, graph: Option<GraphId>) -> Mentions {
        let state = self.0.state.lock().await;
        match graph {
            None => state.mentioned,
            Some(graph) => state
                .graphs
                .get(&graph)
                .map(|g| g.mentions)
                .unwrap_or_default(),
        }
    }
    /// The next graph with statements of the input.
    pub async fn next_graph(&self, after: Option<GraphId>) -> Option<GraphId> {
        let state = self.0.state.lock().await;
        let start = after.map_or(Bound::Unbounded, Bound::Excluded);
        let mut graphs = state.graphs.range((start, Bound::Unbounded));
        graphs
            .find(|(_, graph)| graph.asserted)
            .map(|(name, _)| *name)
    }
    /// Keep one finding, unless it is known.
    pub async fn report(&self, finding: Finding) {
        let mut state = self.0.state.lock().await;
        if state.findings.insert(finding) {
            state.counts.add(finding.kind);
        }
    }
    /// Write all rows of a view to the output, whatever their origin.
    pub async fn publish(&self, graph: GraphId, view: &View) -> io::Result<()> {
        let mut state = self.0.state.lock().await;
        for run in view.runs() {
            let emission = Emission {
                env: self.0.env.clone(),
                texts: self.0.dictionary.texts.clone(),
                style: self.0.style.for_everything(),
                graph,
                run,
                axioms: None,
            };
            let (written, _) = emission.write(&self.0.facts).await?;
            state.written.add(written);
        }
        Ok(())
    }

    /// Write the metadata, if any, and complete the output.
    pub async fn finish(&self, metadata: Option<Metadata>) -> io::Result<Statistics> {
        let shared = &self.0;
        let mut state = shared.state.lock().await;
        if let Some(metadata) = metadata {
            let (style, writer) = match &shared.metadata {
                Some((style, writer)) => (*style, writer),
                None => (shared.style, &shared.facts),
            };
            let written = self.describe(&state, &metadata, style, writer).await?;
            state.written.add(written);
        }
        if let Some((_, writer)) = &shared.metadata {
            writer.finish().await?;
        }
        shared.facts.finish().await?;
        if std::env::var_os("IE_EXPERIMENT_STATS").is_some() {
            self.print_sizes(&state);
        }
        Ok(Statistics {
            asserted: state.asserted,
            inferred: state.inferred - state.hidden,
            hidden: state.hidden,
            emitted: state.written.facts,
            omitted: state.written.omitted,
            metadata: state.written.metadata,
            findings: state.counts,
        })
    }
    /// Write the metadata, with one result at a time for each finding.
    async fn describe(
        &self,
        state: &State,
        metadata: &Metadata,
        style: Style,
        writer: &Writer,
    ) -> io::Result<Written> {
        const PART: usize = 64 * 1024;
        let mut output = Output::new(style);
        metadata.describe(&mut Statements::new(&metadata.run, &mut output))?;
        if metadata.has_report() {
            let mut report = Report::start(metadata, &mut output, state.findings.is_empty())?;
            let mut reader = TextReader::new(&self.0.dictionary.texts);
            for finding in &state.findings {
                // bounded: the at most five terms of one finding.
                let mut texts = HashMap::new();
                let statement = finding.statement.into_iter().flatten();
                for id in statement
                    .chain([finding.member])
                    .chain(finding.graph.name())
                {
                    texts.insert(id, reader.get(id).await?.to_owned());
                }
                report.result(&mut output, finding, |id| texts[&id].as_str())?;
                if output.bytes.len() >= PART {
                    writer.write(std::mem::take(&mut output.bytes)).await?;
                }
            }
        }
        writer.write(output.bytes).await?;
        Ok(output.written)
    }
    /// Sizes for the measurements of the prototype.
    fn print_sizes(&self, state: &State) {
        let env = &self.0.env;
        let (mut rows, mut pos, mut copies) = (0, 0, 0);
        for graph in state.graphs.values() {
            rows += graph.relation.rows();
            for run in graph.relation.runs() {
                pos += run.bytes();
                copies += run.copied().iter().map(|(_, run)| run.bytes()).sum::<u64>();
            }
        }
        let [texts, texts_disk] = self.0.dictionary.texts.stored();
        let [table, frozen] = self.0.dictionary.index_bytes();
        eprintln!(
            "store: workers={} rows={rows} pos_bytes={pos} copy_bytes={copies} terms={} \
             text_bytes={} text_disk_bytes={texts_disk} table_bytes={table} \
             frozen_bytes={frozen} held={} held_peak={} disk_peak={} disk_written={} \
             disk_read={} load_s={:.2} emit_s={:.2} derive_s={:.2}",
            env.budget.workers(),
            self.0.dictionary.len(),
            texts + texts_disk,
            env.budget.held(),
            env.budget.peak(),
            env.disk.peak(),
            env.disk.written.load(std::sync::atomic::Ordering::Relaxed),
            env.disk.read.load(std::sync::atomic::Ordering::Relaxed),
            Times::seconds(&env.times.load),
            Times::seconds(&env.times.emit),
            Times::seconds(&env.times.derive),
        );
    }
}
/// Something that has the rows of a graph at one moment.
pub(in crate::cli) trait AsView: crate::reasoning::TripleSource<Term = Id> {
    fn as_view(&self) -> &View;
}
