//! What a run takes from a shapes graph: that of `--shapes`, or of the inputs.
use super::{
    args::Args,
    check::Purpose,
    metadata::Input,
    shape_files::ShapeFiles,
    store::{Handle, validation::Basis},
};
use crate::engine::{
    Program, RulesOutcome, ShaclOutcome, ShapesFailure, ShapesOfInput, ShapesOutcome, Validation,
};
use std::io;

pub(super) struct Shacl {
    pub validation: Option<Validation>,
    /// The rules, ready to run.
    pub program: Option<Program>,
    /// What there is to say so far.
    pub outcome: ShaclOutcome,
    /// What the metadata says about each file.
    // bounded: one per command-line argument.
    pub described: Vec<Input>,
}
impl Shacl {
    /// Everything is loaded, and no graph was handed out yet.
    ///
    /// # Errors
    /// The storage failed, or a check cannot use what the input has. A run that is for the
    /// facts still has those of the other rules.
    pub async fn prepare(
        args: &Args,
        storage: &Handle,
        files: Option<ShapeFiles>,
    ) -> anyhow::Result<Self> {
        let mut found = Self {
            validation: None,
            program: None,
            outcome: ShaclOutcome {
                shapes: ShapesOutcome::None,
                rules: RulesOutcome::None,
            },
            described: Vec::new(),
        };
        let is_check = args.purpose == Purpose::Check;
        let basis = |has_rules| match is_check && has_rules {
            true => Basis::Inferred,
            false => Basis::Stated,
        };
        let rules = if let Some(ShapeFiles {
            mut shapes,
            described,
        }) = files
        {
            found.described = described;
            let rules = shapes.rules.take();
            found.validation =
                Validation::with(storage.clone(), shapes, basis(rules.is_some())).await?;
            rules
        } else {
            let input = ShapesOfInput::read(storage, &args.wanted_rules()).await?;
            let (rules, shapes) = input.apart();
            let with_imports = !args.rules().checks();
            let basis = basis(matches!(rules, Ok(Some(_))));
            match Validation::of_input(storage.clone(), shapes, with_imports, basis).await {
                Err(ShapesFailure::Refused(refusal)) if !is_check => {
                    found.outcome.shapes = ShapesOutcome::Refused(refusal);
                }
                validation => found.validation = validation?,
            }
            match rules {
                Ok(rules) => rules,
                Err(refusal) if is_check => {
                    return Err(io::Error::other(format!(
                        "the SHACL rules cannot be used: {refusal}"
                    ))
                    .into());
                }
                Err(refusal) => {
                    found.outcome.rules = RulesOutcome::Refused(refusal);
                    None
                }
            }
        };
        if let Some(rules) = rules {
            found.outcome.rules = RulesOutcome::Applied(rules.count());
            found.program = Some(rules.start(storage).await?);
        }
        Ok(found)
    }
}
