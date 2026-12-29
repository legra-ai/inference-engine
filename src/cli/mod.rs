//! Shared native file-to-RDF command used by the Rust, Python and Node launchers.
mod allocator;
mod args;
mod base;
mod check;
mod codec_io;
mod format;
mod input;
mod limited;
mod lines;
mod mark;
mod metadata;
mod notes;
mod output;
mod outputs;
mod overturned;
mod problems;
mod rdf;
mod rule_files;
mod shacl;
mod shape_files;
mod summary;
mod writer;
use crate::engine::{
    Evaluation, ShapesFailure, ShapesOutcome, Validation, choice, datatypes, finding, id, profile,
    source, spelled, store, thread, work,
};
use args::{Args, Emit};
use check::{Outcome, Purpose};
use metadata::{DatasetMarking, EarlierRuns, Metadata, Run};
use outputs::Outputs;
use overturned::RuleOrigin;
use problems::Problems;
use rule_files::RuleFiles;
use shacl::Shacl;
use shape_files::ShapeFiles;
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
    let worker =
        thread::for_run("inference-engine-cli").spawn(move || -> anyhow::Result<Outcome> {
            cli.validate()?;
            let args = Arc::new(cli);
            // Before any output exists, since most files that cannot run are found here.
            let files = RuleFiles::read(&args)?;
            let shapes = match ShapeFiles::read(&args) {
                Ok(shapes) => shapes,
                Err(error) => {
                    eprintln!("inference-engine: {error:#}");
                    return Ok(Outcome::Refused);
                }
            };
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
            let result = runtime.block_on(execute(args, storage, &outputs, files, shapes));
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
/// Reason over one graph. The result is 1 if it has no conclusions of the user's rules, as one
/// of these can be wrong, and otherwise 0.
async fn close(
    evaluation: &mut Evaluation,
    store: source::Store,
    validation: Option<&mut Validation>,
    origin: &RuleOrigin,
) -> anyhow::Result<u64> {
    let (storage, graph) = (store.storage.clone(), store.graph.name);
    match evaluation.close(store, validation).await {
        Ok(None) => Ok(0),
        Ok(Some(negation)) => {
            storage.report_overturned(graph, &negation).await?;
            Ok(1)
        }
        Err(error) => Err(origin.error(error.into(), &storage, graph).await),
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
    shapes: Option<ShapeFiles>,
) -> anyhow::Result<Outcome> {
    let run = Run::start();
    let work = Arc::new(Work::new(args.max_steps.get()));
    match &files {
        Some(files) => storage.name_terms(&files.program).await?,
        None => storage.expect_rules().await,
    }
    let loader = input::Loader {
        storage: storage.clone(),
        work: work.clone(),
        first_scope: 0,
        args: args.clone(),
    };
    let inputs = tokio::select! {
        // Prefer the parser's own report of a failure.
        biased;
        loaded = loader.load() => loaded?,
        // The output can fail while the parser waits for a pipe.
        error = outputs.stopped() => return Err(error.into()),
    };
    let mut rules = args.evaluated(files.as_ref().map(RuleFiles::program));
    let mut shacl = Shacl::prepare(&args, &storage, shapes).await?;
    if let Some(program) = shacl.program.take() {
        rules.program = Some(program);
        rules.validates_program = args.purpose == Purpose::Check;
    }
    let shown_to = shacl.validation.as_ref().map(Validation::shown_to);
    rules.shown_to = shown_to.unwrap_or_default();
    let mut evaluation = Evaluation::new(storage.clone(), rules, work).await?;
    let Shacl {
        mut validation,
        mut outcome,
        described: shape_files,
        ..
    } = shacl;
    if args.lacks_checks() && !validation.as_ref().is_some_and(Validation::has_shapes) {
        anyhow::bail!(Args::NO_CHECKS);
    }
    let names = evaluation.names.clone();
    let origin = RuleOrigin::new(names, files.as_ref());
    let mut without_rules = 0;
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
            if let Some(validation) = &mut validation {
                evaluation.validate(validation, &mut store).await?;
            }
            without_rules += close(&mut evaluation, store, validation.as_mut(), &origin).await?;
        }
    }
    if let Some(validation) = &mut validation {
        evaluation.validate_implied(validation).await?;
    }
    if let Some(store) = evaluation.implied_graph() {
        without_rules += close(&mut evaluation, store, validation.as_mut(), &origin).await?;
    }
    if let Some(validation) = validation {
        let can_go_on = args.purpose == Purpose::Infer && !validation.is_apart();
        outcome.shapes = match validation.finish().await {
            Err(ShapesFailure::Refused(refusal)) if can_go_on => ShapesOutcome::Refused(refusal),
            validated => ShapesOutcome::Checked(Box::new(validated?)),
        };
    }
    let summary = files.as_ref().map(RuleFiles::summary);
    let has_shapes = outcome.is_reported() || without_rules > 0;
    let metadata = args.metadata(has_shapes).then(|| {
        let mut plans = files.map(|files| files.described).unwrap_or_default();
        plans.extend(shape_files);
        Metadata::new(
            &args,
            run,
            inputs,
            plans,
            earlier.runs,
            has_shapes,
            &marking,
        )
        .with_shapes_on(outcome.seen())
    });
    let results = storage.finish().await?;
    let described = outputs
        .finish(metadata.as_ref(), &results, &outcome, &origin)
        .await?;
    let statistics = results.statistics().await?;
    if !args.quiet {
        let (rules, asserted) = (args.rules_name(), statistics.asserted);
        match args.purpose {
            Purpose::Infer => eprintln!(
                "rules={rules}; asserted={asserted}; inferred={}; emitted={}; metadata={}",
                statistics.inferred, statistics.emitted, described.statements
            ),
            // Not every fact that follows is counted if none is written.
            Purpose::Check => {
                let statements = described.statements;
                eprintln!("rules={rules}; asserted={asserted}; metadata={statements}");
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
            "{}{}",
            storage.combined().await?,
            SpelledValues(storage.spelled_values())
        );
    }
    let problems = Problems {
        args: &args,
        statistics: &statistics,
        shacl: &outcome,
        without_rules,
        described: &described,
    };
    let summary = Summary::new(storage);
    origin.print(&results, &summary, without_rules).await?;
    problems.print(&summary).await?;
    if !args.quiet {
        eprint!("{}", statistics.unused);
    }
    Ok(Outcome::Complete {
        fails: problems.fail_a_check(),
        without_rules: without_rules > 0,
    })
}
