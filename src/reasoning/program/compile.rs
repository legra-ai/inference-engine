//! From portable Datalog to rules over numbered variables and constants.
use super::{
    Focus, OwnRelations, ProgramError, Relation, Rule, RuleConstant, RuleReference,
    compiler::{Compiler, Constants},
    signature::{Head, Signature},
    unfolded::Unfolded,
};
use crate::reasoning::{ExecutionProfile, RuleSelection};
use datalog_structural_model::{
    self as datalog, Literal, PredicateSymbol, Program, RuleHead, RuleIndex,
};
use rdf_reasoning::{OwlCardinalityRuleId, OwlContradictionRuleId, OwlListRuleId, RuleId};
use std::{collections::HashMap, num::NonZeroUsize};

#[cfg(all(test, feature = "engine"))]
thread_local! {
    /// How many times this thread has compiled the rules of a selection.
    pub(crate) static COMPILED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A checked rule program that this engine can execute.
///
/// Every premise and conclusion is a triple of the graph, that is the relation
/// `rdf_reasoning::TRIPLE_RELATION`. Any number of premises and
/// variables is possible, and constants in every position; [`RuleConstant`] says how a
/// constant names a term. Rules can depend on their own conclusions. A rule without
/// premises is a fact. A rule can conclude several triples. Its premises can look into
/// triple terms, but it cannot make a new one.
///
/// A premise can be negated if it is one triple without triple terms in it, and if the
/// program is stratified. The proof of a conclusion has only the other premises.
///
/// ```
/// use datalog_structural_model::Program;
/// use inference_engine::reasoning::RuleProgram;
/// use rdf_reasoning::RuleId;
///
/// let program = Program::try_new(vec![RuleId::ScmSvf1.definition()])?;
/// assert_eq!(RuleProgram::try_new(&program)?.rules(), 1);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug, Default)]
pub struct RuleProgram {
    /// The constants, which the rules refer to by position.
    // bounded: the constants of one finite program.
    pub(super) constants: Vec<RuleConstant>,
    /// Rules without premises, and the facts of data that belongs to the program.
    // bounded: as the shared model limits the rules of a program.
    pub(super) facts: Vec<Rule<usize>>,
    /// The other rules. Each stratum is complete before the next one starts.
    // bounded: as the shared model limits the rules of a program.
    pub(super) strata: Vec<Vec<Rule<usize>>>,
    /// Whether the rules of a stratum go on in the later ones, since these can bring them
    /// new premises.
    pub(super) goes_on: bool,
    pub(super) relations: OwnRelations,
}

impl RuleProgram {
    /// Compile a Datalog program over the triples of a graph.
    ///
    /// # Errors
    /// An invalid program, a language feature that the engine does not have, or a
    /// relation other than the triples of the graph. Nothing is ever left out.
    pub fn try_new(program: &Program) -> Result<Self, ProgramError> {
        Self::compile(program, RuleReference::Program, &Signature::GRAPH)
    }
    /// Like [`Self::try_new`], for a program that was translated from other rules. Proofs
    /// name the rule that `origin` gives.
    ///
    /// # Errors
    /// As for [`Self::try_new`]. The error names the rule of `program`.
    pub(crate) fn for_rules(
        program: &Program,
        origin: impl Fn(RuleIndex) -> RuleIndex,
    ) -> Result<Self, ProgramError> {
        let name = |rule| RuleReference::Program(origin(rule));
        Self::compile(program, name, &Signature::TRANSLATION)
    }
    /// The same for the translation of one rule, `owner`, that runs for a node.
    #[cfg(feature = "engine")]
    pub(crate) fn for_focus(
        program: &Program,
        owner: RuleIndex,
        focus: Option<&Focus>,
    ) -> Result<Self, ProgramError> {
        let name = |_| RuleReference::Program(owner);
        Self::compile_for(program, name, &Signature::TRANSLATION, focus)
    }
    /// Compile some definitions of the shared catalogue over other relations.
    pub(in crate::reasoning) fn native(
        rules: Vec<datalog::Rule>,
        signature: &Signature<'_>,
    ) -> Result<Self, ProgramError> {
        Self::catalogue(rules, RuleReference::Program, signature)
    }
    /// One inconsistency rule of the shared catalogue.
    pub(in crate::reasoning) fn contradiction(rule: OwlContradictionRuleId) -> Self {
        let signature = Signature {
            premises: &[Relation::Triple, Relation::ZeroCardinality],
            head: Head::Violation(rule.witness_relation()),
            is_translation: false,
        };
        let name = |_| RuleReference::Contradiction(rule);
        Self::catalogue([rule.definition()], name, &signature)
            .expect("every inconsistency rule has only supported premises")
    }
    /// One rule of the shared catalogue for a maximum cardinality of 1.
    pub(in crate::reasoning) fn single(rule: OwlCardinalityRuleId) -> Self {
        let signature = Signature {
            premises: &[Relation::Triple, Relation::OneCardinality],
            head: Head::Triple,
            is_translation: false,
        };
        let name = |_| RuleReference::Cardinality(rule);
        Self::catalogue([rule.definition()], name, &signature)
            .expect("every rule about one value has only supported premises")
    }
    /// The first rule of a list clause for lists of one length.
    pub(in crate::reasoning) fn list(clause: OwlListRuleId, length: NonZeroUsize) -> Self {
        let rules = clause.rules(length);
        let mut rules = rules.expect("a caller asks for short lists only");
        let name = |_| RuleReference::List(clause);
        Self::catalogue(rules.next(), name, &Signature::GRAPH)
            .expect("every list clause has only supported premises")
    }
    /// How many rules there are, facts included. A rule counts once for each triple that
    /// it concludes.
    #[must_use]
    pub fn rules(&self) -> usize {
        self.facts.len() + self.strata.iter().map(Vec::len).sum::<usize>()
    }
    /// How many of them conclude facts, and not rows that only other rules read.
    #[cfg(test)]
    #[cfg(feature = "engine")]
    pub(crate) fn concluding(&self) -> usize {
        let rules = self.strata.iter().flatten();
        self.facts.len() + rules.filter(|rule| rule.defines().is_none()).count()
    }
    /// How many groups of rules are completed one after the other. Without negation all
    /// rules are in one.
    #[must_use]
    pub fn strata(&self) -> usize {
        self.strata.len()
    }

    /// Whether some rule asks for the absence of facts or puts them in groups, so that a
    /// later fact can make an earlier conclusion wrong.
    #[must_use]
    pub fn has_negation(&self) -> bool {
        let mut rules = self.strata.iter().flatten();
        rules.any(Rule::is_revocable)
    }

    pub(super) fn compile(
        program: &Program,
        name: impl Fn(RuleIndex) -> RuleReference,
        signature: &Signature<'_>,
    ) -> Result<Self, ProgramError> {
        Self::compile_for(program, name, signature, None)
    }
    fn compile_for(
        program: &Program,
        name: impl Fn(RuleIndex) -> RuleReference,
        signature: &Signature<'_>,
        focus: Option<&Focus>,
    ) -> Result<Self, ProgramError> {
        program.validate().map_err(ProgramError::Invalid)?;
        Self::compile_valid(program, name, signature, focus)
    }
    /// Compile rules of the shared catalogue. Each is valid, since `datalog::Rule::try_new` has
    /// made it. Together they are too: only a negation or a group can make an order impossible,
    /// and they have none.
    fn catalogue(
        rules: impl IntoIterator<Item = datalog::Rule>,
        name: impl Fn(RuleIndex) -> RuleReference,
        signature: &Signature<'_>,
    ) -> Result<Self, ProgramError> {
        let rules = rules.into_iter().collect();
        let program = Program { rules };
        debug_assert_eq!(program.validate(), Ok(()));
        Self::compile_valid(&program, name, signature, None)
    }
    /// The stratum of each rule, and how many strata there are.
    ///
    /// Only a negation or a group makes a rule wait for others. To find out for which ones takes
    /// time with the square of the number of rules, so nobody asks without need.
    pub(super) fn order(program: &Program) -> Result<(Vec<usize>, usize), ProgramError> {
        let mut literals = program.rules.iter().flat_map(|rule| &rule.body);
        if literals.any(|one| matches!(one, Literal::Negative(_) | Literal::Aggregate(_))) {
            let order = program.stratify().map_err(ProgramError::Invalid)?;
            return Ok((order.rule_stratum, order.strata.len()));
        }
        let count = program.rules.len();
        Ok((vec![0; count], count.min(1)))
    }
    fn compile_valid(
        program: &Program,
        name: impl Fn(RuleIndex) -> RuleReference,
        signature: &Signature<'_>,
        focus: Option<&Focus>,
    ) -> Result<Self, ProgramError> {
        let mut constants = Constants::default();
        let (unfolded, relations) = match signature.is_translation {
            true => {
                let unfolded = Unfolded::of(program, &name);
                let relations = unfolded.relations();
                (unfolded, relations)
            }
            false => (Unfolded::unchanged(program), OwnRelations::default()),
        };
        let program = unfolded.program();
        let (order, count) = Self::order(&program)?;
        let mut facts = Vec::new();
        let mut strata = vec![Vec::new(); count];
        // The rules that put their matches into the same groups run together, when all of them can.
        // bounded: the groups of one finite program.
        let mut complete: HashMap<&PredicateSymbol, usize> = HashMap::new();
        for (rule, stratum) in program.rules.iter().zip(&order) {
            if let ([Literal::Aggregate(_)], RuleHead::Atom(head)) = (&rule.body[..], &rule.head) {
                let last = complete.entry(&head.predicate).or_default();
                *last = (*last).max(*stratum);
            }
        }
        for (index, rule) in program.rules.iter().enumerate() {
            let id = unfolded.origin(index);
            let compiler = Compiler::new(id, signature, &mut constants, &unfolded, &relations);
            let compiler = compiler.for_focus(focus);
            let rules = compiler.rules(name(id), rule)?;
            let is_fact = |rule: &Rule<usize>| rule.defines().is_none();
            if rule.body.is_empty() && rules.iter().all(is_fact) {
                facts.extend(rules);
            } else {
                let last = match (&rule.body[..], &rule.head) {
                    ([Literal::Aggregate(_)], RuleHead::Atom(head)) => {
                        complete.get(&head.predicate)
                    }
                    _ => None,
                };
                strata[*last.unwrap_or(&order[index])].extend(rules);
            }
        }
        // What a `GROUP` reads is in lower strata. The rules that read its groups can be in the
        // same one, so it gets one of its own before them.
        let parts = strata.into_iter().flat_map(|rules| {
            let is_grouping = |rule: &Rule<usize>| rule.grouping.is_some();
            let (groupings, others): (Vec<_>, Vec<_>) = rules.into_iter().partition(is_grouping);
            [groupings, others]
        });
        let strata = parts.filter(|rules| !rules.is_empty()).collect();
        Ok(Self {
            constants: constants.into_terms(),
            facts,
            strata,
            goes_on: false,
            relations,
        })
    }
}
impl From<&RuleSelection> for RuleProgram {
    fn from(selection: &RuleSelection) -> Self {
        Self::of(selection.rules())
    }
}
impl RuleProgram {
    /// A program of rules of the flat catalogue.
    pub(in crate::reasoning) fn of(rules: impl Iterator<Item = RuleId>) -> Self {
        #[cfg(all(test, feature = "engine"))]
        COMPILED.set(COMPILED.get() + 1);
        // bounded: at most the rules of the flat catalogue.
        let rules: Vec<_> = rules.collect();
        let definitions = rules.iter().map(|rule| rule.definition());
        let name = |index: RuleIndex| rules[index.get()].into();
        Self::catalogue(definitions, name, &Signature::GRAPH)
            .expect("every rule block has only supported rules")
    }
}
impl From<ExecutionProfile> for RuleProgram {
    fn from(profile: ExecutionProfile) -> Self {
        Self::of(profile.rules().iter().copied())
    }
}
