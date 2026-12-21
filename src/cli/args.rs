use super::profile::{IgnoredDatatype, Profile};
use clap::{Parser, ValueEnum};
use std::{
    num::{NonZeroU32, NonZeroU64, NonZeroUsize},
    path::{Path, PathBuf},
};
#[derive(Clone, Copy, Debug, ValueEnum, PartialEq)]
pub(super) enum Format {
    Nt,
    Nq,
    Ttl,
    Trig,
}
impl Format {
    pub fn from_path(path: &Path) -> anyhow::Result<Self> {
        match path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("nt") => Ok(Self::Nt),
            Some("nq") => Ok(Self::Nq),
            Some("ttl") => Ok(Self::Ttl),
            Some("trig") => Ok(Self::Trig),
            _ => anyhow::bail!(
                "unknown RDF format for {}; use .nt/.nq/.ttl/.trig or an explicit format",
                path.display()
            ),
        }
    }
    pub fn rdf(self) -> oxrdfio::RdfFormat {
        match self {
            Self::Nt => oxrdfio::RdfFormat::NTriples,
            Self::Nq => oxrdfio::RdfFormat::NQuads,
            Self::Ttl => oxrdfio::RdfFormat::Turtle,
            Self::Trig => oxrdfio::RdfFormat::TriG,
        }
    }
}
#[derive(Clone, Copy, Debug, ValueEnum, PartialEq)]
pub(super) enum Emit {
    All,
    Asserted,
    Inferred,
}
#[derive(Parser, Debug)]
#[command(
    name = "inference-engine",
    version,
    about = "Infer RDF/RDFS facts from RDF files.",
    after_help = "The output ends with metadata about the run: data quality findings, provenance and
a description of each input. In nq and trig it is in a named graph of its own.
Turtle/N-Triples inputs share the default graph. Named graphs are isolated.
Assertions stream during parsing; inference follows input EOF. Diagnostics use stderr.
Use --buffer-output to withhold data until parsing and inference succeed.
The rdfs profile computes the finite RDFS closure and reports datatype errors;
rdfs-subclass and rdfs-core run only their rules, without axioms or datatypes."
)]
pub(super) struct Args {
    /// RDF files; no files means stdin. Use - once to mix stdin with files.
    #[arg(num_args=0.., default_value = "-")]
    pub inputs: Vec<PathBuf>,
    /// What to infer: the RDFS closure, rdfs, or only the rules of rdfs-core or
    /// rdfs-subclass.
    #[arg(long, default_value = "rdfs")]
    pub profile: Profile,
    /// Do not interpret a datatype, such as xsd:date, rdf:JSON or a full IRI, or all
    /// of them with "all". Repeat for more. Literals of the datatype stay as they
    /// are. xsd:string, rdf:langString and rdf:dirLangString cannot be ignored.
    #[arg(long = "ignore-datatype", value_name = "DATATYPE")]
    pub ignored_datatypes: Vec<IgnoredDatatype>,
    /// Also emit the triples that hold in every graph, such as the RDFS axioms, and
    /// the blank nodes that the standard requires.
    #[arg(long)]
    pub include_axioms: bool,
    /// Fail with status 1 if a graph is inconsistent under the rdfs profile's
    /// datatypes. By default the command reports the errors and continues.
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
    /// Stage output on disk; publish only after successful parsing and inference.
    /// File replacement is atomic; stdout writes cannot be rolled back.
    #[arg(long)]
    pub buffer_output: bool,
    /// Parent directory for an isolated, automatically removed disk scratch database.
    #[arg(long)]
    pub scratch_dir: Option<PathBuf>,
    #[arg(long, default_value = "128")]
    pub max_rounds: NonZeroU32,
    #[arg(long, default_value = "1000000")]
    pub max_inferred: NonZeroU64,
    #[arg(long, default_value = "10000000")]
    pub max_steps: NonZeroU64,
    #[arg(long, default_value = "1073741824")]
    pub max_scratch_bytes: NonZeroU64,
    #[arg(long, default_value = "1073741824")]
    pub max_output_bytes: NonZeroU64,
    /// Total bytes read across all inputs.
    #[arg(long, default_value = "1073741824")]
    pub max_input_bytes: NonZeroU64,
    /// Maximum bytes read per document; this is not a process memory limit.
    #[arg(long, default_value = "67108864")]
    pub max_document_bytes: NonZeroU64,
    #[arg(long, default_value = "1048576")]
    pub max_term_bytes: NonZeroUsize,
    #[arg(long, default_value = "64")]
    pub max_depth: NonZeroU32,
    /// Suppress successful-run statistics; errors are always reported.
    #[arg(short, long)]
    pub quiet: bool,
}

impl Args {
    /// Whether the run reports the quality of the data; only `rdfs` checks it.
    pub fn quality(&self) -> bool {
        !self.no_quality && self.profile == Profile::Rdfs
    }
    /// Whether inferred triples that hold in every graph are left out.
    pub fn hides_axioms(&self) -> bool {
        self.profile == Profile::Rdfs && !self.include_axioms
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
    pub fn validate(&self) -> anyhow::Result<()> {
        let destination = self.facts();
        if self.output_format.is_none()
            && let Some(p) = destination
        {
            Format::from_path(p)?;
        }
        if self.profile != Profile::Rdfs {
            for (used, name) in [
                (!self.ignored_datatypes.is_empty(), "--ignore-datatype"),
                (self.include_axioms, "--include-axioms"),
            ] {
                if used {
                    anyhow::bail!("{name} requires --profile rdfs");
                }
            }
        }
        if self.profile != Profile::Rdfs && self.strict {
            anyhow::bail!("--strict requires --profile rdfs; other profiles check nothing");
        }
        if self.inputs.iter().filter(|p| p.as_os_str() == "-").count() > 1 {
            anyhow::bail!("stdin can be read only once");
        }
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
