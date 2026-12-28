//! The terms that rule files name.
use super::{rule_queries::KnownQueries, service::Handle};
use crate::{
    engine::{
        datatypes::Mentions,
        id::{Id, TermClass},
        named_term::NamedTerm,
    },
    reasoning::{RuleConstant, RuleProgram},
};
use rdf_reasoning::RdfMappedDatatypeSet;
use std::{collections::HashMap, io};

/// Where the constants of the program are in the dictionary.
pub(super) struct Named {
    // bounded: the constants of one finite program.
    terms: HashMap<RuleConstant, Id>,
    /// Whether a rule looks into triple terms.
    pub opens: bool,
    /// Whether a rule reads what a `GROUP` calculated, or where a path leads.
    pub groups: bool,
    /// Whether a rule asks what is in the input.
    pub input: bool,
    pub made: Made,
}
/// What the rules can calculate.
pub(super) struct Made {
    /// Whether they can make terms at all.
    pub terms: bool,
    pub triple_terms: bool,
    /// The datatypes that a rule says a value has.
    pub datatypes: RdfMappedDatatypeSet,
    /// Whether the datatype can also come from the data.
    pub any_datatype: bool,
}
impl Made {
    fn of(program: &RuleProgram, queried: Mentions) -> io::Result<Self> {
        Ok(Self {
            terms: program.makes_terms(),
            triple_terms: program.makes_triple_terms(),
            datatypes: match program.makes_terms() {
                true => Mentions::of_program(program)?.with(queried).0,
                false => RdfMappedDatatypeSet::EMPTY,
            },
            any_datatype: program.makes_any_datatype(),
        })
    }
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
    /// Remember the triple terms of the input for rules that are found in it.
    pub async fn expect_rules(&self) {
        self.0.lexicon.watch_triple_terms().await;
    }
    /// Put the terms of a program into the dictionary: before those of the input, or after
    /// them if [`Self::expect_rules`] came first. They count as terms of the input when
    /// somebody asks which names or literals it has.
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
        let queries = self.0.queries.get();
        let queried = queries.map(|known| known.mentions);
        let named = self.0.named.set(Named {
            terms,
            opens,
            groups: program.reads_groups(),
            input: program.reads_input() || queries.is_some_and(KnownQueries::reads_input),
            made: Made::of(program, queried.unwrap_or_default())?,
        });
        named.map_err(|_| io::Error::other("a run has one program"))
    }
    /// The term of a constant. `None` if no rule file has it.
    pub fn named(&self, constant: &RuleConstant) -> Option<Id> {
        self.0.named.get()?.terms.get(constant).copied()
    }
}
