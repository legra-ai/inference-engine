//! Literals that rules state although they have no value.
use crate::cli::{args::Args, id::TermClass, named_term::NamedTerm, store::TermLimits};
use crate::reasoning::{RuleConstant, RuleProgram, RuleReference};
use rdf_reasoning::RdfMappedDatatypeSet;
use std::io;

/// Finds literals that are ill-typed, or too long to tell.
///
/// The closure derives nothing from such a literal of an input, and reports it. A rule that
/// states one would make a problem of its own in each graph, so the rule is refused.
pub(super) struct Unvalued {
    recognized: RdfMappedDatatypeSet,
    limits: TermLimits,
}
impl Unvalued {
    pub fn new(args: &Args) -> Self {
        Self {
            recognized: args.recognized_datatypes(),
            limits: args.term_limits(),
        }
    }
    /// The first one that a rule or a data block states, as a term or in a triple term.
    pub fn find<'p>(
        &self,
        program: &'p RuleProgram,
    ) -> io::Result<Option<(RuleReference, &'p RuleConstant)>> {
        for (rule, constant) in program.concluded() {
            if let Some(literal) = self.within(constant)? {
                return Ok(Some((rule, literal)));
            }
        }
        Ok(None)
    }
    fn within<'p>(&self, constant: &'p RuleConstant) -> io::Result<Option<&'p RuleConstant>> {
        if let RuleConstant::Triple(parts) = constant {
            for part in parts.iter() {
                if let Some(literal) = self.within(part)? {
                    return Ok(Some(literal));
                }
            }
            return Ok(None);
        }
        let term = NamedTerm::new(constant)?.encoded(self.limits)?;
        let is_unvalued = matches!(
            term.class,
            TermClass::UncertainLiteral(datatype) if self.recognized.contains(datatype)
        );
        Ok(is_unvalued.then_some(constant))
    }
}
