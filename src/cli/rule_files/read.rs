//! Reads the text of one rule file.
use crate::cli::{
    args::Args,
    base::{DocumentBase, InputRoot},
    input::LimitedReader,
    metadata::{DocumentKind, Fingerprint, Input, SourceFile},
};
use crate::sparql_rl::{ParseOptions, RuleLimits, RuleSet, RuleSource, SyntaxLimits};
use std::{fs::File, io::Read, path::Path};

/// A rule file that was read and checked by itself.
pub(super) struct RuleFile {
    pub source: RuleSource,
    pub rules: RuleSet,
    /// What the metadata says about it.
    pub described: Input,
}
impl RuleFile {
    pub fn read(path: &Path, root: &InputRoot, args: &Args) -> anyhow::Result<Self> {
        let file = SourceFile::open(path, args.record_paths)?;
        let syntax = SyntaxLimits::standard();
        // One byte more shows that a text is too long, without reading all of it.
        let longest = syntax.text_bytes() as u64 + 1;
        let mut total = args.max_document_bytes.get();
        let fingerprint = Fingerprint::new(file.as_ref());
        let mut reader = LimitedReader::new(
            Box::new(File::open(path)?.take(longest)),
            total,
            &mut total,
            fingerprint,
        );
        let mut text = String::new();
        reader.read_to_string(&mut text)?;
        let fingerprint = reader.into_fingerprint();
        let base = DocumentBase::of(path, root, args.base.as_ref(), args.record_paths)?;
        let options = ParseOptions {
            base: base.parsed()?,
            limits: syntax,
        };
        let limits = RuleLimits::standard();
        let rules = RuleSet::parse(&text, &options, &limits).map_err(Self::problem)?;
        // Messages about this file alone do not have to say which one it is.
        let checked = rules.clone().check(&limits).map_err(Self::problem)?;
        checked.executable(&limits).map_err(Self::problem)?;
        Ok(Self {
            source: RuleSource::new(&path.display().to_string()),
            rules,
            described: Input::new(file, DocumentKind::Rules, fingerprint, None)?,
        })
    }
    /// The message of an error without its cause, which it repeats.
    fn problem(error: impl std::fmt::Display) -> anyhow::Error {
        anyhow::anyhow!("{error}")
    }
}
