//! Which statements shapes are checked against.
use super::{profile::Rules, store::validation::Basis, validation::ShapesRefusal};
use crate::shacl::{Entailment, Shapes};

/// Which statements shapes are checked against.
///
/// Reasoning can hide the mistake that a shape looks for: by the range of its property, a value
/// can get the class that a shape requires. Other shapes are written for complete data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "cli", derive(clap::ValueEnum))]
pub enum ShapesOn {
    /// Those of the input.
    Stated,
    /// Those of the input, and all that the rules of the run infer from them.
    Inferred,
}
/// What the shapes of a run see.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Seen {
    Stated,
    /// Also what the SHACL rules of the shapes graph infer, without the other rules of the run.
    Program,
    /// Everything that the run infers.
    Everything,
}
impl Seen {
    /// The name in the metadata of a run.
    #[cfg(feature = "cli")]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Stated => "stated",
            Self::Program => "shacl-rules",
            Self::Everything => "inferred",
        }
    }
    pub const fn basis(self) -> Basis {
        match self {
            Self::Stated => Basis::Stated,
            Self::Program | Self::Everything => Basis::Inferred,
        }
    }
}
/// What decides about that.
#[derive(Clone, Debug)]
pub(crate) struct View {
    /// What the caller wants, if anything.
    pub choice: Option<ShapesOn>,
    /// What the named rules of the run are, of what shapes can ask for.
    // bounded: by the kinds of entailment.
    pub entailed: Vec<Entailment>,
    /// Whether the run is only for findings.
    pub is_check: bool,
}
impl View {
    pub fn new(choice: Option<ShapesOn>, rules: &Rules, is_check: bool) -> Self {
        let regimes = [Entailment::Rdfs, Entailment::Owl2Rl].into_iter();
        Self {
            choice,
            entailed: regimes.filter(|regime| rules.entails(*regime)).collect(),
            is_check,
        }
    }
    /// What these shapes see. `has_program` is whether SHACL rules run.
    ///
    /// # Errors
    /// They ask for facts that the run does not infer, or that they must not see.
    pub fn of(&self, shapes: &Shapes, has_program: bool) -> Result<Seen, ShapesRefusal> {
        let has_program = has_program && self.is_check;
        let mut seen = if has_program {
            Seen::Program
        } else {
            Seen::Stated
        };
        for entailment in shapes.entailments() {
            if *entailment == Entailment::Rules {
                if !has_program {
                    continue;
                }
            } else {
                seen = Seen::Everything;
            }
            if self.choice == Some(ShapesOn::Stated) {
                return Err(ShapesRefusal::NotSeen(*entailment));
            }
            if *entailment != Entailment::Rules && !self.entailed.contains(entailment) {
                return Err(ShapesRefusal::NotInferred(*entailment));
            }
        }
        match self.choice {
            Some(ShapesOn::Inferred) => Ok(Seen::Everything),
            _ => Ok(seen),
        }
    }
}
