//! Which arguments do not go together.
use super::Args;
use crate::cli::{format::Format, link_target::LinkTarget, rule_files::RuleChoice};
use anyhow::Context;
use std::{
    fs::File,
    path::{Path, PathBuf},
};

impl Args {
    /// Opening an output empties it, so an input that cannot be read has to be known before.
    fn validate_inputs(&self) -> anyhow::Result<()> {
        for path in self.inputs.iter().filter(|p| p.as_os_str() != "-") {
            self.validate_input(path)
                .with_context(|| format!("reading {}", path.display()))?;
        }
        Ok(())
    }
    fn validate_input(&self, path: &Path) -> anyhow::Result<()> {
        if self.input_format.is_none() {
            Format::from_path(path)?;
        }
        let found = path.metadata()?;
        if found.is_dir() {
            anyhow::bail!("it is a directory");
        }
        // A pipe can be opened only once.
        if found.is_file() {
            File::open(path)?;
        }
        Ok(())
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
        // A pipe has no canonical path on Linux.
        if let Ok(target) = path.canonicalize() {
            for input in &self.inputs {
                if input.as_os_str() != "-"
                    && input.canonicalize().is_ok_and(|input| input == target)
                {
                    anyhow::bail!("output must not replace an input file");
                }
            }
            for file in self.rule_files() {
                if file.canonicalize().is_ok_and(|file| file == target) {
                    anyhow::bail!("output must not replace a rule file");
                }
            }
            for file in &self.shapes {
                if file.canonicalize().is_ok_and(|file| file == target) {
                    anyhow::bail!("output must not replace a shapes file");
                }
            }
        }
        Ok(())
    }
    fn same_file(a: &Path, b: &Path) -> anyhow::Result<bool> {
        let place = |path: &Path| -> anyhow::Result<PathBuf> {
            let target = LinkTarget::of(path)?;
            let path = match target {
                LinkTarget::Path(path) => path,
                LinkTarget::Descriptor(path) => return Ok(path),
                LinkTarget::Stdout => return Ok(PathBuf::from("/dev/stdout")),
            };
            if let Ok(path) = path.canonicalize() {
                return Ok(path);
            }
            let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
            let parent = parent.unwrap_or(Path::new(".")).canonicalize()?;
            Ok(parent.join(path.file_name().unwrap_or_default()))
        };
        Ok(place(a)? == place(b)?)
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
        if self.rule_sets.contains(&RuleChoice::None) && self.rule_sets.len() > 1 {
            anyhow::bail!("--rules none does not go together with other rules");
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
                "--strict requires --rules rdfs, owl-equality, owl-consistency or owl-lists; \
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
        if self.shapes.iter().any(|path| path.as_os_str() == "-") {
            anyhow::bail!("--shapes needs a file, not stdin");
        }
        self.validate_distributions()?;
        if destination.is_some() || self.metadata_output.is_some() {
            self.validate_inputs()?;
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
            if !self.metadata(!self.shapes.is_empty()) {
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
