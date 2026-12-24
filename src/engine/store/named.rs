//! The terms that rule files name.
use super::service::Handle;
use crate::{
    engine::{
        id::{Id, TermClass},
        named_term::NamedTerm,
    },
    reasoning::{RuleConstant, RuleProgram},
};
use std::{collections::HashMap, io};

/// Where the constants of the program are in the dictionary.
pub(super) struct Named {
    // bounded: the constants of one finite program.
    terms: HashMap<RuleConstant, Id>,
    /// Whether a rule looks into triple terms.
    pub opens: bool,
}
impl Named {
    /// Those that are of this class, sorted.
    fn of(&self, is_wanted: impl Fn(TermClass) -> bool) -> Vec<Id> {
        let terms = self.terms.values().copied();
        // bounded: the constants of one finite program.
        let mut terms: Vec<_> = terms.filter(|term| is_wanted(term.class())).collect();
        terms.sort_unstable();
        terms
    }
    pub fn triple_terms(&self) -> Vec<Id> {
        self.of(|class| class == TermClass::Triple)
    }
    /// The IRIs, as the rule files have them.
    pub fn iris(&self) -> impl Iterator<Item = &str> {
        self.terms.keys().filter_map(|constant| match constant {
            RuleConstant::Iri(iri) => Some(iri.as_str()),
            _ => None,
        })
    }
    pub fn literals(&self) -> Vec<Id> {
        self.of(TermClass::is_literal)
    }
}
impl Handle {
    /// Put the terms of a program into the dictionary, before those of the input. They count
    /// as terms of the input when somebody asks which names or literals it has.
    pub async fn name_terms(&self, program: &RuleProgram) -> io::Result<()> {
        let lexicon = &self.0.lexicon;
        let opens = program.reads_triple_terms();
        if opens {
            lexicon.watch_triple_terms().await;
        }
        let mut terms = HashMap::with_capacity(program.constants().len());
        for constant in program.constants() {
            let term = NamedTerm::new(constant)?.encoded(lexicon.limits())?;
            terms.insert(constant.clone(), lexicon.resolve_one(&term).await?);
        }
        let named = self.0.named.set(Named { terms, opens });
        named.map_err(|_| io::Error::other("a run has one program"))
    }
    /// The term of a constant. `None` if no rule file has it.
    pub fn named(&self, constant: &RuleConstant) -> Option<Id> {
        self.0.named.get()?.terms.get(constant).copied()
    }
}
