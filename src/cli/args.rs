use super::{
    base::BaseIri,
    check::Purpose,
    format::Format,
    metadata::{DistributionName, PathRecording},
    profile::{IgnoredDatatype, RuleSet, Rules},
};
use clap::{Parser, ValueEnum};
use rdf_reasoning::{NumericIdentityPolicy, RdfMappedDatatypeSet};
use std::{
    num::{NonZeroU32, NonZeroU64, NonZeroUsize},
    path::{Path, PathBuf},
};
use xsd_datatypes::XSD_NUMERIC_INTERPRETATION_MAX_BYTES;
#[derive(Clone, Copy, Debug, ValueEnum, PartialEq)]
pub(super) enum Emit {
    All,
    Asserted,
    Inferred,
    /// For a check.
    #[value(skip)]
    Nothing,
}
/// How the output has terms that are equal.
#[derive(Clone, Copy, Debug, ValueEnum, PartialEq)]
pub(super) enum SameAs {
    /// The input as it is, and every fact once, for one of them, with which others are
    /// equal to it.
    Linked,
    /// Each fact once, for one of them, and which others are equal to it.
    Compact,
    /// Every fact for each of them.
    Expanded,
}
impl SameAs {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Linked => "linked",
            Self::Compact => "compact",
            Self::Expanded => "expanded",
        }
    }
}
#[derive(Parser, Debug)]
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
are not used; stderr tells about them.
Rule sets combine: --rules rdfs,owl-relational and --rules rdfs --rules owl-relational
run the union of their rules. The owl- blocks are not OWL 2 RL: not all rules
for datatypes are there, so owl2-rl is refused."
)]
pub(super) struct Args {
    /// RDF files; no files means stdin. Use - once to mix stdin with files.
    #[arg(num_args=0.., default_value = "-")]
    pub inputs: Vec<PathBuf>,
    /// What to infer: the RDFS closure, rdfs, and the rules of rdfs-subclass,
    /// rdfs-owl-common, rdfs-core, owl-relational, owl-equality, owl-lists or
    /// owl-consistency.
    /// Separate with commas or repeat; the result is the union. Defaults to every
    /// complete block: rdfs,owl-relational,owl-equality,owl-consistency,owl-lists. Any
    /// --rules replaces the default.
    #[arg(
        long = "rules",
        value_name = "RULES",
        value_delimiter = ',',
        default_values = crate::DEFAULT_RULE_SETS
    )]
    pub rule_sets: Vec<RuleSet>,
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
    /// File replacement is atomic; stdout writes cannot be rolled back.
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
    /// Maximum work steps of all graphs together; unlimited by default.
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
    pub fn budget(&self) -> super::store::Budget {
        let memory = self.max_memory.map(|mib| mib.get().saturating_mul(1 << 20));
        super::store::Budget::new(memory, self.workers)
    }
    /// How large a term may be.
    pub fn term_limits(&self) -> super::store::TermLimits {
        const MOST_INTERPRETED: NonZeroUsize =
            NonZeroUsize::new(XSD_NUMERIC_INTERPRETATION_MAX_BYTES).unwrap();
        super::store::TermLimits {
            text: self.max_term_bytes.get(),
            value: self.max_term_bytes.min(MOST_INTERPRETED),
        }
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
        IgnoredDatatype::recognized(&self.ignored_datatypes)
    }
    /// The union of the rule sets.
    pub fn rules(&self) -> Rules {
        Rules::new(&self.rule_sets)
    }
    /// Whether the run reports the quality of the data; only `rdfs` and equality
    /// check it.
    pub fn quality(&self) -> bool {
        !self.no_quality && self.rules().checks()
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
    pub fn metadata(&self) -> bool {
        !self.no_metadata && (self.quality() || !self.no_provenance || !self.no_distribution)
    }
    /// The destination of the facts, or stdout.
    pub fn facts(&self) -> Option<&Path> {
        self.output
            .as_deref()
            .filter(|path| *path != Path::new("-"))
    }
    /// A file that can be written without replacing an input.
    fn validate_destination(&self, path: &Path) -> anyhow::Result<()> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        if !parent.is_dir() {
            anyhow::bail!("output parent is not a directory: {}", parent.display());
        }
        if path.is_dir() {
            anyhow::bail!("output is a directory: {}", path.display());
        }
        if path.exists() {
            let target = path.canonicalize()?;
            for input in &self.inputs {
                if input.as_os_str() != "-" && input.canonicalize()? == target {
                    anyhow::bail!("output must not replace an input file");
                }
            }
        }
        Ok(())
    }
    fn same_file(a: &Path, b: &Path) -> anyhow::Result<bool> {
        let place = |path: &Path| -> anyhow::Result<PathBuf> {
            if path.exists() {
                return Ok(path.canonicalize()?);
            }
            let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
            let parent = parent.unwrap_or(Path::new(".")).canonicalize()?;
            Ok(parent.join(path.file_name().unwrap_or_default()))
        };
        Ok(place(a)? == place(b)?)
    }
    /// The IRI that the user gave the input at `path`, if any.
    pub fn distribution(&self, path: &Path) -> Option<&DistributionName> {
        self.distributions.iter().find(|name| name.names(path))
    }
    /// Each `--distribution` names one input, and each input has at most one.
    fn validate_distributions(&self) -> anyhow::Result<()> {
        for name in &self.distributions {
            if !self.inputs.iter().any(|input| name.names(input)) {
                anyhow::bail!(
                    "--distribution {name} names no input; give the path as among the inputs"
                );
            }
        }
        for input in &self.inputs {
            if self
                .distributions
                .iter()
                .filter(|name| name.names(input))
                .count()
                > 1
            {
                anyhow::bail!("--distribution is given twice for {}", input.display());
            }
        }
        Ok(())
    }
    pub fn validate(&self) -> anyhow::Result<()> {
        let destination = self.facts();
        if self.output_format.is_none()
            && let Some(p) = destination
        {
            Format::from_path(p)?;
        }
        if !self.rules().closure() {
            for (used, name) in [
                (!self.ignored_datatypes.is_empty(), "--ignore-datatype"),
                (self.include_axioms, "--include-axioms"),
            ] {
                if used {
                    anyhow::bail!("{name} requires --rules rdfs");
                }
            }
        }
        if !self.rules().checks() && self.strict {
            anyhow::bail!(
                "--strict requires --rules rdfs, owl-equality or owl-consistency; \
                 other rules check nothing"
            );
        }
        if !self.rules().equality() {
            for (used, name) in [
                (self.same_as.is_some(), "--same-as"),
                (self.numeric_identity.is_some(), "--numeric-identity"),
            ] {
                if used {
                    anyhow::bail!("{name} requires --rules owl-equality");
                }
            }
        }
        if self.inputs.iter().filter(|p| p.as_os_str() == "-").count() > 1 {
            anyhow::bail!("stdin can be read only once");
        }
        self.validate_distributions()?;
        if let Some(path) = destination {
            self.validate_destination(path)?;
        }
        if let Some(path) = &self.metadata_output {
            if path == Path::new("-") {
                anyhow::bail!(
                    "--metadata-output needs a file; metadata follows the facts by default"
                );
            }
            if !self.metadata() {
                anyhow::bail!("--metadata-output has nothing to write: all metadata is left out");
            }
            Format::from_path(path)?;
            self.validate_destination(path)?;
            if let Some(facts) = destination
                && Self::same_file(path, facts)?
            {
                anyhow::bail!("--metadata-output must differ from the output");
            }
        }
        Ok(())
    }
}
