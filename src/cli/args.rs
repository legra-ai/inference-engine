mod validation;

pub(super) use super::choice::{Emit, SameAs};
use super::{
    base::BaseIri,
    check::Purpose,
    format::Format,
    metadata::{DistributionName, PathRecording},
    notes::Stderr,
    profile::{IgnoredDatatype, LiteralMeaning, RuleSet, Rules},
    rule_files::RuleChoice,
};
use crate::engine::{
    self, Limits, Program, ScratchFiles, Settings, ShapesOn, ShapesView, ShownTo,
    unvalued::Unvalued,
};
use crate::shacl::{self, DisallowedSeverities};
use clap::Parser;
use rdf_reasoning::{NumericIdentityPolicy, RdfMappedDatatypeSet};
use std::{
    num::{NonZeroU32, NonZeroU64, NonZeroUsize},
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Parser, Debug)]
#[command(
    name = "inference-engine",
    version,
    about = "Infer RDF/RDFS facts from RDF files.",
    after_help = "inference-engine check [OPTIONS] [INPUTS]... finds the same problems, writes no facts and
fails if the data has a violation. See inference-engine check --help.

The output ends with metadata about the run: data quality findings, provenance and
a description of each input. In nq and trig it is in a named graph of its own.
Turtle/N-Triples inputs share the default graph. Named graphs are isolated.
Assertions stream during parsing; inference follows input EOF. Diagnostics use stderr.
Use --buffer-output to withhold data until parsing and inference succeed.
--rules rdfs computes the finite RDFS closure and reports datatype errors;
rdfs-subclass, rdfs-core, owl-relational and owl-equality run only their rules,
without axioms or datatypes. owl-equality, for owl:sameAs, functional properties,
restrictions to one value and keys,
also reports terms that cannot be equal; --same-as selects how equal terms are written.
Literals with one value, such as 1 and 01, are one term for its rules; --numeric-identity
selects which numbers are the same.
owl-consistency derives nothing and reports facts that contradict each other, such as a
member of two disjoint classes; --strict ends the run with an error instead.
owl-lists is for property chains, intersections, unions and enumerations. Malformed lists
are not used, and are data quality findings.
Rule sets combine: --rules rdfs,owl-relational and --rules rdfs --rules owl-relational
run the union of their rules. rdfs with the four owl- blocks is OWL 2 RL, all 78 rules,
and owl2-rl is a name for it.
--rules my-rules.srl runs only the rules of that file, and --rules owl2-rl,my-rules.srl both
to a common fixpoint."
)]
pub(super) struct Args {
    /// RDF files; no files means stdin. Use - once to mix stdin with files.
    #[arg(num_args=0.., default_value = "-")]
    pub inputs: Vec<PathBuf>,
    /// What to infer: owl2-rl, the RDFS closure, rdfs, or the rules of rdfs-subclass,
    /// rdfs-owl-common, rdfs-core, owl-relational, owl-equality, owl-lists or
    /// owl-consistency, or of a file with SPARQL 1.2 RL rules: its name ends in .srl or has
    /// a folder, as ./my-rules. Separate with commas or repeat; the result is the union. The
    /// default, rdfs,owl-relational,owl-equality,owl-consistency,owl-lists, is owl2-rl.
    /// Any --rules replaces it. SHACL rules among the inputs, or in the files of --shapes, run
    /// too, and with "none" only they do.
    #[arg(
        long = "rules",
        value_name = "RULES",
        value_delimiter = ',',
        default_values = crate::DEFAULT_RULE_SETS
    )]
    pub rule_sets: Vec<RuleChoice>,
    /// Check the data against the SHACL shapes of this file, and apply its SHACL rules. Its
    /// statements are no data. Repeat for more files. Shapes and rules among the inputs are
    /// then only data; without this option they are used.
    #[arg(long, value_name = "FILE")]
    pub shapes: Vec<PathBuf>,
    /// What the shapes are checked against: "stated", the statements of the input, or
    /// "inferred", also all that the rules of the run infer from them. The default is
    /// "stated", as inference can hide the mistake that a shape looks for, or what
    /// sh:entailment in the shapes graph asks for.
    #[arg(long, value_enum, value_name = "FACTS", hide_possible_values = true)]
    pub shapes_on: Option<ShapesOn>,
    /// The severities whose results make sh:conforms false, with commas in between: violation,
    /// warning, info, debug, trace, IRIs of others, or "any" for all. The default is that of
    /// SHACL 1.2, violation,warning,info; in SHACL 1.0 it is any.
    #[arg(long, value_name = "SEVERITIES")]
    pub conformance_disallows: Option<DisallowedSeverities>,
    /// Do not interpret a datatype, such as xsd:date, rdf:JSON or a full IRI, or all
    /// of them with "all". Repeat for more. Literals of the datatype stay as they
    /// are. xsd:string, rdf:langString and rdf:dirLangString cannot be ignored.
    #[arg(long = "ignore-datatype", value_name = "DATATYPE")]
    pub ignored_datatypes: Vec<IgnoredDatatype>,
    /// Also emit the triples that hold in every graph, such as the RDFS axioms, and
    /// the blank nodes that the standard requires.
    #[arg(long)]
    pub include_axioms: bool,
    /// Fail with status 1 if a graph is inconsistent: by its datatypes, by terms that
    /// cannot be equal, or by the rules of owl-consistency. By default the command
    /// reports what it finds and continues.
    #[arg(long)]
    pub strict: bool,
    /// Destination file; defaults to stdout. Direct output may contain a partial result.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Override all input formats. Stdin defaults to nq, which also accepts nt.
    #[arg(long, value_enum)]
    pub input_format: Option<Format>,
    /// Output format; defaults to output extension, or nq on stdout.
    #[arg(long, value_enum)]
    pub output_format: Option<Format>,
    /// Leave out the validation report with the data quality findings.
    #[arg(long)]
    pub no_quality: bool,
    /// Leave out when, how and from what the output was made.
    #[arg(long)]
    pub no_provenance: bool,
    /// Leave out the description of each input: name, size, checksum.
    #[arg(long)]
    pub no_distribution: bool,
    /// Give an input an IRI of your own instead of the one from its checksum, as
    /// <PATH>=<IRI>, with the path as given among the inputs and - for stdin. Repeat
    /// for more inputs. The path is not in the output.
    #[arg(
        long = "distribution",
        value_name = "PATH=IRI",
        allow_hyphen_values = true
    )]
    pub distributions: Vec<DistributionName>,
    /// Record the local path of each input file: "full" as a file: IRI, which is
    /// also the base of its relative IRIs, or "hash" as its SHA-256, which only
    /// hides it from casual readers. Without it no path is in the output.
    #[arg(
        long,
        value_enum,
        value_name = "MODE",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "full"
    )]
    pub record_paths: Option<PathRecording>,
    /// The folder IRI, ending in /, that relative IRIs of Turtle and TriG inputs
    /// resolve below: each file at its path below the folder it shares with the
    /// inputs in its home or top folder, stdin at the IRI itself. By default file:/// takes its place. A base
    /// in the document wins.
    #[arg(long, value_name = "IRI")]
    pub base: Option<BaseIri>,
    /// Write facts only; the same as the three options above together.
    #[arg(long)]
    pub no_metadata: bool,
    /// Write the metadata to this file instead of after the facts. The extension
    /// selects the format.
    #[arg(long, value_name = "FILE", conflicts_with = "no_metadata")]
    pub metadata_output: Option<PathBuf>,
    /// Which completed facts to emit. Assertions win duplicates.
    #[arg(long, value_enum, default_value = "all")]
    pub emit: Emit,
    /// How to write terms that are equal. By default, "linked", the statements of the
    /// input stay as they are, one of the equal terms has every fact, and an owl:sameAs
    /// fact links each other term to it. "compact" writes the statements of the input
    /// for that one term too, and so nothing before inference ends. "expanded" writes
    /// every fact for each term: n equal terms have n x n owl:sameAs facts.
    #[arg(long, value_enum, value_name = "FORM", hide_possible_values = true)]
    pub same_as: Option<SameAs>,
    /// When two numbers are the same value: "xsd-strict" if they also have the same
    /// datatype; "xsd-value-spaces", the default and what OWL 2 RL says, also if one is an
    /// integer and one a decimal; "exact-number" also if one is a float or a double. It is
    /// for literals such as 1, 01 and 1.0, which are then one term for the rules.
    #[arg(long, value_name = "POLICY")]
    pub numeric_identity: Option<NumericIdentityPolicy>,
    /// Stage output on disk; publish only after successful parsing and inference.
    /// File replacement is atomic and keeps mode and links; stdout writes cannot be rolled back.
    #[arg(long)]
    pub buffer_output: bool,
    /// Directory for scratch files, used when memory is short and removed at the end.
    #[arg(long)]
    pub scratch_dir: Option<PathBuf>,
    /// Memory to use, in MiB. By default it follows from the memory of the machine or
    /// the limit of the container.
    #[arg(long, value_name = "MIB")]
    pub max_memory: Option<NonZeroU64>,
    /// Threads that reason; by default as many as the machine or container allows.
    #[arg(long, value_name = "COUNT")]
    pub workers: Option<NonZeroUsize>,
    /// Maximum rounds of each run of the rules; unlimited by default.
    #[arg(long, default_value_t = NonZeroU32::MAX, hide_default_value = true)]
    pub max_rounds: NonZeroU32,
    /// Maximum inferred facts of all graphs together; unlimited by default.
    #[arg(long, default_value_t = NonZeroU64::MAX, hide_default_value = true)]
    pub max_inferred: NonZeroU64,
    /// Maximum work steps of all graphs together, about one for each row that is looked
    /// at; unlimited by default. The number of a run can differ a little with --workers.
    #[arg(long, default_value_t = NonZeroU64::MAX, hide_default_value = true)]
    pub max_steps: NonZeroU64,
    /// Maximum size of the scratch files. By default it can grow until little
    /// space is left on its volume.
    #[arg(long, default_value_t = NonZeroU64::MAX, hide_default_value = true)]
    pub max_scratch_bytes: NonZeroU64,
    /// Maximum bytes written to the output; unlimited by default.
    #[arg(long, default_value_t = NonZeroU64::MAX, hide_default_value = true)]
    pub max_output_bytes: NonZeroU64,
    /// Maximum bytes read from all inputs together; unlimited by default.
    #[arg(long, default_value_t = NonZeroU64::MAX, hide_default_value = true)]
    pub max_input_bytes: NonZeroU64,
    /// Maximum bytes read from each input; unlimited by default.
    #[arg(long, default_value_t = NonZeroU64::MAX, hide_default_value = true)]
    pub max_document_bytes: NonZeroU64,
    /// Maximum bytes of one term. It bounds memory, and so does the depth.
    #[arg(long, default_value = "16777216")]
    pub max_term_bytes: NonZeroUsize,
    /// Maximum nesting of triple terms.
    #[arg(long, default_value = "64")]
    pub max_depth: NonZeroU32,
    /// Suppress successful-run statistics and the list of the first findings; how many
    /// there are, and errors, are always reported.
    #[arg(short, long)]
    pub quiet: bool,
    /// Whether to write facts, or only to check the data.
    #[arg(skip)]
    pub purpose: Purpose,
}

impl Args {
    /// What the store needs to know of the run.
    pub fn settings(&self) -> Settings {
        let rules = self.rules();
        Settings {
            memory: self.max_memory.map(|mib| mib.get().saturating_mul(1 << 20)),
            workers: self.workers,
            scratch: match &self.scratch_dir {
                Some(folder) => ScratchFiles::In(folder.clone()),
                None => ScratchFiles::System,
            },
            max_scratch_bytes: self.max_scratch_bytes.get(),
            max_inferred: self.max_inferred.get(),
            max_steps: self.max_steps.get(),
            terms: self.term_limits(),
            emit: self.emit,
            same_as: rules.equality().then(|| self.same_as()),
            numeric_identity: self.numeric_identity(),
            datatypes: self.recognized_datatypes(),
            checked: rules.checks().then(|| rules.selection().clone()),
            hides_axioms: self.hides_axioms(),
            strict: self.strict,
            now: SystemTime::now(),
        }
    }
    /// The same for the store of the shapes files, which nothing is derived from.
    pub fn shape_settings(&self) -> Settings {
        Settings {
            emit: Emit::Nothing,
            same_as: None,
            checked: None,
            hides_axioms: false,
            ..self.settings()
        }
    }
    /// The arguments with the shapes files as inputs. Their names tell their formats.
    pub fn for_shapes(&self) -> Self {
        Self {
            inputs: self.shapes.clone(),
            input_format: None,
            distributions: Vec::new(),
            ..self.clone()
        }
    }
    /// What the run derives, with the rules of the rule files.
    pub fn evaluated(&self, program: Option<Program>) -> engine::Rules {
        let rules = self.rules();
        engine::Rules {
            selection: rules.selection().clone(),
            closure: rules.closure(),
            program,
            validates_program: false,
            shown_to: ShownTo::default(),
            datatypes: self.recognized_datatypes(),
            include_axioms: self.include_axioms,
            strict: self.strict.then_some(&Stderr as _),
            limits: Limits {
                rounds: self.max_rounds,
                inferred: self.max_inferred,
                steps: self.max_steps,
                scratch_bytes: self.max_scratch_bytes,
                term_bytes: self.max_term_bytes,
                depth: self.max_depth,
            },
        }
    }
    /// The rules of a shapes graph that the run takes.
    pub fn wanted_rules(&self) -> engine::RulesWanted {
        let limits = self.term_limits();
        let closure = self.rules().closure();
        engine::RulesWanted {
            purpose: match self.purpose {
                Purpose::Infer => shacl::Purpose::Inference,
                Purpose::Check => shacl::Purpose::Validation,
            },
            unvalued: closure.then(|| Unvalued::new(self.recognized_datatypes(), limits)),
            has_others: self.rule_files().next().is_some(),
            disallowed: self.disallowed(),
        }
    }
    /// Which results make data not conform.
    pub fn disallowed(&self) -> DisallowedSeverities {
        self.conformance_disallows.clone().unwrap_or_default()
    }
    /// What decides which facts the shapes see.
    pub fn shapes_view(&self) -> ShapesView {
        ShapesView::new(
            self.shapes_on,
            &self.rules(),
            self.purpose == Purpose::Check,
        )
    }
    /// How large a term may be.
    pub fn term_limits(&self) -> super::store::TermLimits {
        super::store::TermLimits::new(self.max_term_bytes)
    }
    /// How the output has equal terms.
    pub fn same_as(&self) -> SameAs {
        self.same_as.unwrap_or(SameAs::Linked)
    }
    /// When two numbers are the same.
    pub fn numeric_identity(&self) -> NumericIdentityPolicy {
        self.numeric_identity
            .unwrap_or(NumericIdentityPolicy::XsdValueSpaces)
    }
    /// The datatypes whose literals have a value.
    pub fn recognized_datatypes(&self) -> RdfMappedDatatypeSet {
        self.rules().datatypes(&self.ignored_datatypes)
    }
    /// The union of the named rule sets.
    pub fn rules(&self) -> Rules {
        let meaning = LiteralMeaning::new(self.numeric_identity(), &self.ignored_datatypes);
        // bounded: one per command-line argument.
        let named: Vec<RuleSet> = self
            .rule_sets
            .iter()
            .filter_map(|choice| match choice {
                RuleChoice::Named(set) => Some(*set),
                RuleChoice::File(_) | RuleChoice::None => None,
            })
            .collect();
        Rules::new(&named, meaning)
    }
    /// The rule files, as given.
    pub fn rule_files(&self) -> impl Iterator<Item = &Path> {
        self.rule_sets.iter().filter_map(|choice| match choice {
            RuleChoice::Named(_) | RuleChoice::None => None,
            RuleChoice::File(path) => Some(path.as_path()),
        })
    }
    /// Every rule set and rule file, for the statistics.
    pub fn rules_name(&self) -> String {
        let rules = self.rules();
        let named = (!rules.is_empty()).then(|| rules.name());
        let files = self.rule_files().map(|path| path.display().to_string());
        // bounded: one per command-line argument.
        let names: Vec<_> = named.into_iter().chain(files).collect();
        match names.is_empty() {
            true => "none".to_owned(),
            false => names.join(","),
        }
    }
    /// Whether the run reports the quality of the data, which only some rules and shapes
    /// check.
    pub fn quality(&self, has_shapes: bool) -> bool {
        !self.no_quality && (has_shapes || self.rules().checks())
    }
    pub const NO_CHECKS: &str = "check needs shapes, or --rules rdfs, owl-equality, \
                                 owl-consistency or owl-lists; other rules check nothing";
    /// Whether this is a check whose rules check nothing, so that it needs shapes.
    pub fn lacks_checks(&self) -> bool {
        self.purpose == Purpose::Check && !self.rules().checks()
    }
    /// Whether inferred triples that hold in every graph are left out.
    pub fn hides_axioms(&self) -> bool {
        self.rules().closure() && !self.include_axioms
    }
    /// The longest line that can hold one statement. It bounds the memory of the
    /// line reader, however large the input is.
    pub fn max_line_bytes(&self) -> NonZeroUsize {
        // Four terms, and escapes that are longer than what they stand for.
        const TERM_ROOM: NonZeroUsize = NonZeroUsize::new(16).unwrap();
        let document = NonZeroUsize::try_from(self.max_document_bytes).unwrap_or(NonZeroUsize::MAX);
        self.max_term_bytes.saturating_mul(TERM_ROOM).min(document)
    }
    pub fn metadata(&self, has_shapes: bool) -> bool {
        !self.no_metadata
            && (self.quality(has_shapes) || !self.no_provenance || !self.no_distribution)
    }
    /// The destination of the facts, or stdout.
    pub fn facts(&self) -> Option<&Path> {
        self.output
            .as_deref()
            .filter(|path| *path != Path::new("-"))
    }
    /// The IRI that the user gave the input at `path`, if any.
    pub fn distribution(&self, path: &Path) -> Option<&DistributionName> {
        self.distributions.iter().find(|name| name.names(path))
    }
}
