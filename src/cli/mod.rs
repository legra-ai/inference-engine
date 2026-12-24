//! Shared native file-to-RDF command used by the Rust, Python and Node launchers.
mod allocator;
mod args;
mod base;
mod check;
mod closure;
mod codec_io;
mod format;
mod input;
mod lines;
mod metadata;
mod output;
mod outputs;
mod overturned;
mod printer;
mod profile;
mod rdf;
mod rule_files;
mod summary;
mod terms;
mod writer;
use crate::engine::{
    Short, choice, datatypes, finding, findings, id, named_term, source, spelled, store, work,
};
use crate::reasoning::{Reasoner, RunLimits};
use args::{Args, Emit};
use check::{Outcome, Purpose};
use closure::Closures;
use findings::Findings;
use metadata::{DatasetMarking, EarlierRuns, Metadata, Run};
use outputs::Outputs;
use overturned::EndedRun;
use printer::Printer;
use profile::Rules;
use rule_files::RuleFiles;
use spelled::SpelledValues;
use std::{ffi::OsString, io, sync::Arc};
use store::Handle;
use summary::Summary;
use work::Work;

/// Run the command with arguments excluding its executable name and return an exit code.
///
/// Data uses OS stdout and diagnostics use OS stderr. Execution is isolated on a
/// dedicated thread, so an embedding caller's async runtime is never nested.
/// Direct output can contain a valid prefix on failure. Buffered mode withholds
/// data until parsing, inference and serialization succeed.
///
/// With the GNU C library, this process returns freed blocks of 64 KiB and more to
/// the system from now on, so that a memory limit is not used up by them.
pub fn run(args: Vec<OsString>) -> u8 {
    allocator::return_freed_memory();
    let (purpose, args) = Purpose::of(args);
    let cli = match purpose.parse(args) {
        Ok(cli) => cli,
        Err(error) => {
            let status = if error.use_stderr() { 2 } else { 0 };
            return match error.print() {
                Ok(()) => status,
                Err(_) => purpose.status(Outcome::Failed),
            };
        }
    };
    let worker = std::thread::Builder::new()
        .name("inference-engine-cli".into())
        .spawn(move || -> anyhow::Result<Outcome> {
            cli.validate()?;
            let args = Arc::new(cli);
            // Before any output exists, since most files that cannot run are found here.
            let files = RuleFiles::read(&args)?;
            let (outputs, storage) = Outputs::open(&args)?;
            let mut runtime = match storage.workers() {
                1 => tokio::runtime::Builder::new_current_thread(),
                workers => {
                    let mut runtime = tokio::runtime::Builder::new_multi_thread();
                    runtime.worker_threads(workers);
                    runtime
                }
            };
            let runtime = runtime.enable_time().build()?;
            let result = runtime.block_on(execute(args, storage, &outputs, files));
            drop(runtime);
            outputs.join()?;
            result
        });
    let result = match worker {
        Ok(worker) => worker
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("native CLI worker panicked").into())),
        Err(error) => Err(error.into()),
    };
    purpose.status(result.unwrap_or_else(|error| {
        eprintln!("inference-engine: {error:#}");
        Outcome::Failed
    }))
}
/// The configured execution of the rules, applied to each graph in turn.
enum Plan {
    Rules {
        rules: Rules,
        reasoner: Reasoner,
        /// Whether a contradiction ends the run.
        strict: bool,
    },
    Closure(Box<Closures>),
}
impl Plan {
    fn new(args: &Args, storage: &Handle, files: Option<&RuleFiles>) -> anyhow::Result<Self> {
        let rules = args.rules();
        let selection = rules.selection();
        let without = (!storage.has_equality()).then(|| selection.without_equality());
        let selection = without.flatten().unwrap_or_else(|| selection.clone());
        Ok(if rules.closure() {
            Self::Closure(Box::new(Closures::new(args, &selection, files)?))
        } else {
            let limits = RunLimits::new(args.max_rounds, args.max_inferred, args.max_steps);
            let mut reasoner = Reasoner::for_rules(&selection, limits);
            if let Some(files) = files {
                reasoner = reasoner.with_program(&files.program);
            }
            Self::Rules {
                rules,
                reasoner,
                strict: args.strict,
            }
        })
    }
    /// One graph. The future of a whole run is large, and without a box each caller has
    /// room for it on its stack.
    async fn run(&mut self, mut store: source::Store) -> anyhow::Result<()> {
        if store.graph.is_output() {
            store.graph.open_triple_terms().await?;
        }
        Box::pin(self.close(store)).await
    }
    async fn close(&mut self, mut store: source::Store) -> anyhow::Result<()> {
        match self {
            Self::Rules {
                reasoner, strict, ..
            } => {
                let (storage, graph) = (store.storage.clone(), store.graph.name);
                if *strict {
                    let mut conflicts = Printer::new(storage, graph);
                    let mut closed = reasoner.extend(&mut store, None, &mut conflicts).await?;
                    reasoner
                        .check(&mut store, &mut closed, &mut conflicts)
                        .await?;
                    if conflicts.finish().await? {
                        anyhow::bail!("{} is inconsistent", conflicts.graph(graph).await?);
                    }
                } else {
                    let mut conflicts = Findings { storage, graph };
                    let mut closed = reasoner.extend(&mut store, None, &mut conflicts).await?;
                    reasoner
                        .check(&mut store, &mut closed, &mut conflicts)
                        .await?;
                }
                store.graph.complete().await?;
                Ok(())
            }
            Self::Closure(closures) => Box::pin(closures.run(store)).await,
        }
    }
    fn print_notes(&self) {
        match self {
            Self::Rules { rules, .. } if rules.is_empty() => {}
            Self::Rules { rules, .. } => eprintln!(
                "{}: {}; no axioms or datatypes",
                rules.name(),
                rules.selection().summary()
            ),
            Self::Closure(closures) => closures.print_notes(),
        }
    }
}
/// Load the input, reason over each graph and publish the result.
///
/// Storage and input parsing have their own threads. This future only exchanges
/// messages with them, so it never blocks its executor.
async fn execute(
    args: Arc<Args>,
    storage: Handle,
    outputs: &Outputs,
    files: Option<RuleFiles>,
) -> anyhow::Result<Outcome> {
    let run = Run::start();
    let work = Arc::new(Work::new(args.max_steps.get()));
    if let Some(files) = &files {
        storage.name_terms(&files.program).await?;
    }
    let loader = input::Loader {
        storage: storage.clone(),
        work: work.clone(),
        args: args.clone(),
    };
    let inputs = tokio::select! {
        // Prefer the parser's own report of a failure.
        biased;
        loaded = loader.load() => loaded?,
        // The output can fail while the parser waits for a pipe.
        error = outputs.stopped() => return Err(error.into()),
    };
    storage.settle_equality(args.rules().selection()).await?;
    let mut plan = Plan::new(&args, &storage, files.as_ref())?;
    if args.hides_axioms() && (files.is_some() || !storage.is_empty().await) {
        // Learn what holds in every graph, to tell it from facts about the input.
        let mentioned = files.as_ref().map(|files| files.mentions);
        let mentions = storage.mentions().await.with(mentioned.unwrap_or_default());
        let empty = storage.axioms(mentions);
        let store = source::Store::new(storage.clone(), empty, work.clone());
        plan.run(store).await?;
    }
    let ended = |graph| EndedRun {
        storage: &storage,
        files: files.as_ref(),
        graph,
    };
    let mut earlier = EarlierRuns::default();
    let mut marking = DatasetMarking::default();
    let mut after = None;
    let mut graphs = 0_u64;
    while let Some(graph) = storage.next_graph(after).await? {
        let name = graph.name;
        after = Some(name);
        let mut store = source::Store::new(storage.clone(), graph, work.clone());
        marking.observe(&mut store).await?;
        // What an earlier run stated about itself is passed on, not reasoned over.
        if earlier.recognize(&mut store).await? {
            if args.emit == Emit::Inferred || storage.waits() {
                EarlierRuns::publish(&mut store).await?;
            }
        } else {
            if let Err(error) = plan.run(store).await {
                return Err(ended(name).explain(error).await);
            }
            graphs += 1;
        }
    }
    if graphs == 0 && (args.include_axioms || files.is_some()) {
        // An empty input is one empty default graph, with a nonempty closure, or with the
        // facts that rules state.
        let store = source::Store::new(storage.clone(), storage.empty_graph(), work.clone());
        let name = store.graph.name;
        if let Err(error) = plan.run(store).await {
            return Err(ended(name).explain(error).await);
        }
    }
    let summary = files.as_ref().map(RuleFiles::summary);
    let metadata = args.metadata().then(|| {
        let files = files.map(|files| files.described).unwrap_or_default();
        Metadata::new(&args, run, inputs, files, earlier.runs, &marking)
    });
    let results = storage.finish().await?;
    let described = outputs.finish(metadata.as_ref(), &results).await?;
    let statistics = results.statistics().await?;
    if !args.quiet {
        let (rules, asserted) = (args.rules_name(), statistics.asserted);
        match args.purpose {
            Purpose::Infer => eprintln!(
                "rules={rules}; asserted={asserted}; inferred={}; emitted={}; metadata={}",
                statistics.inferred, statistics.emitted, described
            ),
            // Not every fact that follows is counted if none is written.
            Purpose::Check => {
                eprintln!("rules={rules}; asserted={asserted}; metadata={described}");
            }
        }
        if statistics.scratch > 0 {
            let mebibytes = statistics.scratch.div_ceil(1 << 20);
            eprintln!("scratch files took up to {mebibytes} MiB");
        }
        plan.print_notes();
        if let Some(rules) = summary {
            eprintln!("{rules}");
        }
        if statistics.hidden > 0 && args.purpose == Purpose::Infer {
            let triples = match statistics.hidden {
                1 => "1 inferred triple holds in every graph and is".to_owned(),
                many => format!("{many} inferred triples hold in every graph and are"),
            };
            eprintln!("{triples} not listed; --include-axioms adds them");
        }
        if statistics.omitted > 0 && args.purpose == Purpose::Infer {
            let conclusions = match statistics.omitted {
                1 => "1 conclusion was".to_owned(),
                omitted => format!("{omitted} conclusions were"),
            };
            eprintln!(
                "{conclusions} left out, because RDF does not allow, for example, a literal \
                 as a subject"
            );
        }
        eprint!(
            "{}{}{}",
            storage.combined().await?,
            SpelledValues(storage.spelled_values()),
            storage.unused_lists().await
        );
    }
    if statistics.findings.total() > 0 {
        let merged = args.rules().equality();
        eprintln!(
            "{}{}",
            match statistics.findings.total() {
                1 => "1 data quality finding".to_owned(),
                many => format!("{many} data quality findings"),
            },
            match args.purpose {
                Purpose::Infer => statistics.findings.effect(merged),
                Purpose::Check => "",
            }
        );
        for (kind, count) in statistics.findings.iter() {
            eprintln!("  {}", kind.counted(count));
        }
        if !args.quiet {
            let summary = Summary::new(storage);
            let first = &statistics.first_findings;
            summary.print(first, statistics.findings.total()).await?;
        }
    } else if args.purpose == Purpose::Check && !args.quiet {
        eprintln!("no data quality findings");
    }
    if !args.quiet {
        eprint!("{}", statistics.unused);
    }
    Ok(Outcome::Complete {
        violations: statistics.findings.violations(),
    })
}
