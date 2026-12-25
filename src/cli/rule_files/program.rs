//! All rule files of a run as one program.
use super::read::RuleFile;
use crate::cli::{
    args::Args, base::InputRoot, datatypes::Mentions, metadata::Input, named_term::NamedTerm,
};
use crate::engine::{Program, unvalued::Unvalued};
use crate::reasoning::{RuleProgram, RuleReference};
use crate::sparql_rl::{ExecutableRuleSet, RuleLimits, RuleSet};
use anyhow::Context;
use std::{path::Path, sync::Arc};

/// The rules of the files that `--rules` names, read and checked before anything runs.
pub(in crate::cli) struct RuleFiles {
    pub program: Arc<RuleProgram>,
    /// The same with the names of the rules.
    executable: ExecutableRuleSet,
    /// The datatypes that they mention.
    mentions: Mentions,
    /// What the metadata says about each file.
    // bounded: one per command-line argument.
    pub described: Vec<Input>,
    /// How many rules and data triples there are.
    rules: usize,
    data: usize,
}
impl RuleFiles {
    /// `None` if there is no such file.
    ///
    /// # Errors
    /// The first file that cannot be read, is no rule set, or has a rule that cannot run.
    pub fn read(args: &Args) -> anyhow::Result<Option<Self>> {
        // bounded: one per command-line argument.
        let mut paths: Vec<&Path> = Vec::new();
        for path in args.rule_files() {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        if paths.is_empty() {
            return Ok(None);
        }
        let root = InputRoot::new(paths.iter().copied());
        let mut files = Vec::with_capacity(paths.len());
        for path in paths {
            let file = RuleFile::read(path, &root, args);
            files.push(file.with_context(|| format!("rule file {}", path.display()))?);
        }
        Self::of(files, args).map(Some)
    }
    fn of(files: Vec<RuleFile>, args: &Args) -> anyhow::Result<Self> {
        let mut described = Vec::with_capacity(files.len());
        let mut sets = Vec::with_capacity(files.len());
        for file in files {
            described.push(file.described);
            sets.push((file.source, file.rules));
        }
        let limits = RuleLimits::standard();
        let all = RuleSet::union(sets);
        let data = all.data_triples();
        let checked = all.check(&limits)?;
        let executable = checked.executable(&limits)?;
        let program = executable.program().clone();
        if args.rules().closure() {
            Self::refuse_unvalued(&executable, args)?;
        }
        let mut mentions = Mentions::default();
        for constant in program.constants() {
            mentions = mentions.with(NamedTerm::new(constant)?.mentions());
        }
        Ok(Self {
            mentions,
            described,
            rules: checked.rule_set().labels().len(),
            data,
            program,
            executable,
        })
    }
    fn refuse_unvalued(executable: &ExecutableRuleSet, args: &Args) -> anyhow::Result<()> {
        let found = Unvalued::new(args.recognized_datatypes(), args.term_limits())
            .find(executable.program())?;
        let Some((reference, literal)) = found else {
            return Ok(());
        };
        let place = Self::place_in(executable, reference);
        anyhow::bail!(
            "{place} states {literal}, which is not a valid literal of its datatype, or too long \
             to tell; --ignore-datatype leaves the datatype out of the reasoning"
        );
    }
    fn place_in(executable: &ExecutableRuleSet, reference: RuleReference) -> String {
        let rule = executable.rule(reference);
        rule.map_or_else(|| "a DATA block".to_owned(), ToString::to_string)
    }
    /// The rules, as the engine takes them.
    pub fn program(&self) -> Program {
        Program {
            rules: self.program.clone(),
            mentions: self.mentions,
        }
    }
    /// Which rule of the files this is, and where it stands.
    pub fn place(&self, reference: RuleReference) -> String {
        Self::place_in(&self.executable, reference)
    }
    /// How many rules there are, in words.
    pub fn summary(&self) -> String {
        let count = |number: usize, one: &str, many: &str| match number {
            1 => format!("1 {one}"),
            number => format!("{number} {many}"),
        };
        let rules = count(self.rules, "rule", "rules");
        let data = count(self.data, "data triple", "data triples");
        let files = count(self.described.len(), "rule file", "rule files");
        format!("{files}: {rules}, {data}")
    }
}
