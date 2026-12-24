//! Shared native file-to-RDF command used by the Rust, Python and Node launchers.
mod allocator;
mod args;
mod base;
mod check;
mod codec_io;
mod format;
mod input;
mod lines;
mod metadata;
mod notes;
mod output;
mod outputs;
mod overturned;
mod profile;
mod rdf;
mod rule_files;
mod summary;
mod writer;
use crate::engine::{
    Evaluation, choice, datatypes, finding, id, named_term, source, spelled, store, work,
};
use args::{Args, Emit};
use check::{Outcome, Purpose};
use metadata::{DatasetMarking, EarlierRuns, Metadata, Run};
use outputs::Outputs;
use overturned::EndedRun;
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
        eprintln!("inference-engine: {error:#}{}", notes::remedy(&error));
        Outcome::Failed
    }))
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
    let rules = args.evaluated(files.as_ref().map(RuleFiles::program));
    let mut evaluation = Evaluation::new(storage.clone(), rules, work).await?;
    let ended = |graph| EndedRun {
        storage: &storage,
        files: files.as_ref(),
        graph,
    };
    let mut earlier = EarlierRuns::default();
    let mut marking = DatasetMarking::default();
    while let Some(mut store) = evaluation.next_graph().await? {
        marking.observe(&mut store).await?;
        // What an earlier run stated about itself is passed on, not reasoned over.
        if earlier.recognize(&mut store).await? {
            if args.emit == Emit::Inferred || storage.waits() {
                EarlierRuns::publish(&mut store).await?;
            }
        } else {
            let name = store.graph.name;
            if let Err(error) = evaluation.close(store).await {
                return Err(ended(name).explain(error.into()).await);
            }
        }
    }
    if let Some(store) = evaluation.implied_graph() {
        let name = store.graph.name;
        if let Err(error) = evaluation.close(store).await {
            return Err(ended(name).explain(error.into()).await);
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
        args.print_notes(evaluation.closure_notes());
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
