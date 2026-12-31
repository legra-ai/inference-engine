//! Programs from parts that were compiled on their own.
#[cfg(feature = "engine")]
use super::RelationsOrigin;
use super::{
    ProgramError, Relation, Rule, RuleConstant, RuleProgram, RuleReference, Slot,
    compiler::Constants, own::SharedRelations,
};
use datalog_structural_model::GroundAtom;
#[cfg(feature = "engine")]
use std::collections::BTreeSet;
use std::collections::{HashMap, HashSet};

impl RuleProgram {
    /// This program with facts of its own, such as those of the `DATA` blocks of a rule
    /// file. They hold in every graph in which the program runs.
    ///
    /// # Errors
    /// The first fact that is no triple of terms.
    pub fn with_data(mut self, data: &[GroundAtom]) -> Result<Self, ProgramError> {
        let mut constants = Constants::of(self.constants);
        for (index, fact) in data.iter().enumerate() {
            let rule = constants.fact(fact).ok().flatten();
            let rule = rule.ok_or(ProgramError::InvalidFact { fact: index })?;
            self.facts.push(rule);
        }
        self.constants = constants.into_terms();
        Ok(self)
    }
    /// The relations with the subclasses of a class, and the class of each.
    #[cfg(feature = "engine")]
    pub(crate) fn subclasses(&self) -> impl Iterator<Item = (usize, &str)> {
        self.relations.subclasses()
    }
    /// The same for all programs of one rule set.
    #[cfg(feature = "engine")]
    pub(crate) fn relations_origin(&self) -> RelationsOrigin {
        self.relations.origin()
    }
    /// The relations with the nodes that conform to a condition, and the number of each.
    #[cfg(feature = "engine")]
    pub(crate) fn conforming(&self) -> impl Iterator<Item = (usize, usize)> {
        let places = self.groups_read().into_iter();
        places.filter_map(|place| Some((place, self.relations.condition(place)?)))
    }
    /// The relations with the triples of queries: the number of each query, and the place in its
    /// template.
    #[cfg(feature = "engine")]
    pub(crate) fn constructed(&self) -> impl Iterator<Item = (usize, [usize; 2])> {
        let places = self.groups_read().into_iter();
        places.filter_map(|place| Some((place, self.relations.template(place)?)))
    }
    /// The relations of this kind that a rule here reads, in their order. A step knows those of
    /// all others, too.
    #[cfg(feature = "engine")]
    fn groups_read(&self) -> BTreeSet<usize> {
        let premises = self.strata.iter().flatten().flat_map(|rule| &rule.premises);
        // bounded: the premises of one finite program.
        let groups = premises.filter_map(|premise| match premise.relation {
            Relation::Group(place) => Some(place),
            _ => None,
        });
        groups.collect()
    }
    /// The same programs with one numbering of relations and of what a run watches, and a program
    /// with all of their constants and all of their rules one after the other. Each of the others
    /// has only its own constants, since a run looks them up before each step.
    pub(crate) fn numbered_together<'a>(
        programs: impl Iterator<Item = &'a Self>,
    ) -> (Vec<Self>, Self) {
        let mut whole = Self::default();
        let mut numbering = Numbering::of(&mut whole);
        let mut numbered = 0;
        let parts: Vec<_> = programs
            .map(|program| {
                let mut parts = numbering.with_relations(program);
                // The store keeps what all of them used together.
                let mut count = 0;
                for watched in Self::revocable(&mut parts.strata) {
                    *watched = watched.map(|number| numbered + number);
                    count += 1;
                }
                numbered += count;
                let common = numbering.with_constants(&parts, &program.constants);
                whole.facts.extend(common.facts);
                whole.strata.extend(common.strata);
                (parts, program)
            })
            .collect();
        numbering.give_to(&mut whole);
        let programs = parts.into_iter().map(|(parts, program)| Self {
            constants: program.constants.clone(),
            relations: whole.relations.clone(),
            facts: parts.facts,
            strata: parts.strata,
            goes_on: program.goes_on,
        });
        // bounded: the layers of one rule set.
        let programs = programs.collect();
        debug_assert!(
            Self::are_told_apart(&whole.strata),
            "two layers have one number"
        );
        (programs, whole)
    }
    /// The number of each `NOT` and `GROUP`, if a run watches it.
    fn revocable(strata: &mut [Vec<Rule<usize>>]) -> impl Iterator<Item = &mut Option<usize>> {
        let rules = strata.iter_mut().flatten();
        rules.flat_map(|rule| {
            let negations = rule.negations.iter_mut().map(|one| &mut one.watched);
            let grouping = rule.grouping.iter_mut().map(|one| &mut one.watched);
            negations.chain(grouping)
        })
    }
    /// Rules that put their matches into the same groups have one number, as these are watched
    /// together.
    fn share_numbers(strata: &mut [Vec<Rule<usize>>]) {
        // bounded: the rules of one finite program.
        let mut known: HashMap<Relation, Option<usize>> = HashMap::new();
        for rule in strata.iter_mut().flatten() {
            if let Some(grouping) = &mut rule.grouping {
                let shared = known.entry(rule.head.relation).or_insert(grouping.watched);
                grouping.watched = *shared;
            }
        }
    }
    /// Whether no two of them have the same number.
    fn are_told_apart(strata: &[Vec<Rule<usize>>]) -> bool {
        // bounded: the rules of one finite program.
        let mut seen = HashSet::new();
        let mut groups = HashSet::new();
        strata.iter().flatten().all(|rule| {
            let mut negations = rule.negations.iter().filter_map(|one| one.watched);
            let is_new = negations.all(|number| seen.insert(number));
            let grouping = rule.grouping.as_ref().and_then(|one| one.watched);
            let is_group = |number| !groups.insert(rule.head.relation) || seen.insert(number);
            is_new && grouping.is_none_or(is_group)
        })
    }
    /// This program, and another one that starts when this one is complete.
    pub(crate) fn then(mut self, later: &Self) -> Self {
        let mut numbering = Numbering::of(&mut self);
        let moved = numbering.take_in(later);
        numbering.give_to(&mut self);
        self.facts.extend(moved.facts);
        self.strata.extend(moved.strata);
        self
    }
    /// This program, and the rules of others, for one common fixpoint. Each of the others is
    /// ordered into strata, but a conclusion of any stratum can be a premise of rules here.
    /// So the rules of each stratum go on in the later ones, and the run watches each `NOT` and
    /// `GROUP`.
    ///
    /// A rule with one of these starts after the others of its stratum. What these conclude is
    /// then no surprise for it.
    ///
    /// The numbers of what is watched follow the strata, but those of the last program come after
    /// all others, in the order that they had. So no two layers have the same number.
    pub(crate) fn extended_by<'a>(&self, others: impl IntoIterator<Item = &'a Self>) -> Self {
        let mut program = self.clone();
        let mut numbering = Numbering::of(&mut program);
        let ends_revocable = |rules: &Vec<Rule<usize>>| rules.iter().any(Rule::is_revocable);
        let mut is_revocable = program.strata.last().is_some_and(ends_revocable);
        // What comes later goes into later strata, so this is the order of the strata too.
        let mut watched = 0;
        for one in Self::revocable(&mut program.strata) {
            *one = Some(watched);
            watched += 1;
        }
        // The first number of the last program, and those that it had itself.
        let mut first = watched;
        // bounded: what one of the programs watches.
        let mut last: Vec<Option<usize>> = Vec::new();
        for other in others {
            let mut moved = numbering.take_in(other);
            first = watched;
            last.clear();
            for one in Self::revocable(&mut moved.strata) {
                last.push(one.replace(watched));
                watched += 1;
            }
            program.facts.extend(moved.facts);
            program.goes_on = true;
            for rules in moved.strata {
                let (revocable, others): (Vec<_>, Vec<_>) =
                    rules.into_iter().partition(Rule::is_revocable);
                // Also a run without other rules can have facts to state and lists to read.
                let is_first = program.strata.is_empty();
                match program.strata.last_mut() {
                    Some(stratum) if !is_revocable => stratum.extend(others),
                    _ if is_first || !others.is_empty() => {
                        program.strata.push(others);
                        is_revocable = false;
                    }
                    _ => {}
                }
                if !revocable.is_empty() {
                    program.strata.push(revocable);
                    is_revocable = true;
                }
            }
        }
        numbering.give_to(&mut program);
        for one in Self::revocable(&mut program.strata) {
            let place = one.and_then(|number| number.checked_sub(first));
            // Either all of them had a number or none had: what was compiled has none, only
            // compiled programs become a step, and here every one gets its number.
            if let Some(own) = place.and_then(|place| last[place]) {
                *one = Some(first + own);
            }
        }
        Self::share_numbers(&mut program.strata);
        debug_assert!(
            Self::are_told_apart(&program.strata),
            "two parts of a program have one number"
        );
        program
    }
    /// The terms that the program names and that a fact can get from it, each with the rule
    /// that states the fact.
    pub(crate) fn concluded(&self) -> impl Iterator<Item = (RuleReference, &RuleConstant)> {
        let rules = self.facts.iter().chain(self.strata.iter().flatten());
        let slots = rules.flat_map(|rule| rule.head.slots.iter().map(|slot| (rule.id, slot)));
        slots.filter_map(|(rule, slot)| match slot {
            Slot::Constant(position) => Some((rule, &self.constants[*position])),
            Slot::Variable(_) => None,
        })
    }
    /// The terms that the program names.
    #[must_use]
    pub fn constants(&self) -> &[RuleConstant] {
        &self.constants
    }
    /// The datatypes of XML Schema that calculated values can have, without those that the
    /// rules or the facts name anyway.
    #[cfg(feature = "engine")]
    pub(crate) fn calculated_datatypes(&self) -> impl Iterator<Item = &'static str> {
        let rules = self.strata.iter().flatten();
        let calculations = rules.flat_map(|rule| &rule.calculations);
        let making = calculations.filter(|calculation| calculation.makes_terms());
        let calculated = making.flat_map(|calculation| calculation.expression().datatypes());
        let groupings = self.strata.iter().flatten().flat_map(|rule| &rule.grouping);
        let aggregates = groupings.flat_map(|grouping| &grouping.aggregates);
        let collected = aggregates.flat_map(|(aggregate, _)| aggregate.datatypes());
        calculated.chain(collected.copied())
    }
    /// Whether a calculated literal can have a datatype that only the data names. A query can
    /// have any expression.
    #[cfg(feature = "engine")]
    pub(crate) fn makes_any_datatype(&self) -> bool {
        let rules = self.strata.iter().flatten();
        let mut calculations = rules.flat_map(|rule| &rule.calculations);
        calculations.any(|calculation| {
            let is_named = |slot: &Slot<usize>| matches!(slot, Slot::Constant(_));
            calculation.makes_terms() && calculation.expression().has_open_datatype(&is_named)
        }) || self.relations.have_constructed()
    }
    /// Whether a rule can make a triple term that the graph does not have.
    #[cfg(feature = "engine")]
    pub(crate) fn makes_triple_terms(&self) -> bool {
        let rules = self.strata.iter().flatten();
        let mut calculations = rules.flat_map(|rule| &rule.calculations);
        calculations.any(|step| step.makes_terms() && step.expression().makes_triple_terms())
            || self.relations.have_constructed()
    }
    /// Whether a rule can make terms that the graph does not have.
    #[cfg(feature = "engine")]
    pub(crate) fn makes_terms(&self) -> bool {
        self.strata.iter().flatten().any(Rule::makes_terms) || self.relations.have_constructed()
    }
    /// Whether the program states facts of its own.
    pub(in crate::reasoning) const fn has_facts(&self) -> bool {
        !self.facts.is_empty()
    }
    /// Whether a fact that comes later can make a `NOT` or `GROUP` wrong.
    pub(in crate::reasoning) fn is_watched(&self) -> bool {
        self.goes_on && self.strata.iter().flatten().any(Rule::is_revocable)
    }
    /// Whether a rule reads what a `GROUP` calculated, or where a path leads.
    #[cfg(feature = "engine")]
    pub(crate) fn reads_groups(&self) -> bool {
        self.strata.iter().flatten().any(Rule::reads_groups)
    }
    /// Whether a rule asks what is in the input.
    #[cfg(feature = "engine")]
    pub(crate) fn reads_input(&self) -> bool {
        self.strata.iter().flatten().any(Rule::reads_input)
    }
    /// Whether a rule looks into triple terms.
    #[must_use]
    pub fn reads_triple_terms(&self) -> bool {
        self.strata.iter().flatten().any(Rule::reads_triple_terms)
    }
}
/// One numbering of the constants and the relations of several programs.
pub(super) struct Numbering {
    constants: Constants,
    relations: SharedRelations,
}
impl Numbering {
    /// That of a program, which has none until it gets this one back.
    pub fn of(program: &mut RuleProgram) -> Self {
        Self {
            constants: Constants::of(std::mem::take(&mut program.constants)),
            relations: SharedRelations::of(std::mem::take(&mut program.relations)),
        }
    }
    pub fn give_to(self, program: &mut RuleProgram) {
        program.constants = self.constants.into_terms();
        program.relations = self.relations.into_relations();
    }
    /// The same rules, with the positions that some constants and relations have here. New
    /// ones are added.
    pub fn take_in(&mut self, program: &RuleProgram) -> Parts {
        let parts = self.with_relations(program);
        self.with_constants(&parts, &program.constants)
    }
    /// The same rules, with the positions that their relations have here.
    fn with_relations(&mut self, program: &RuleProgram) -> Parts {
        let relations = self.relations.include(&program.relations);
        let moved = |rules: &Vec<Rule<usize>>| {
            let rules = rules.iter().cloned().map(|mut rule| {
                rule.move_relations(&relations);
                rule
            });
            rules.collect()
        };
        Parts {
            facts: moved(&program.facts),
            strata: program.strata.iter().map(moved).collect(),
        }
    }
    /// The same rules, with the positions that their constants have here.
    fn with_constants(&mut self, parts: &Parts, constants: &[RuleConstant]) -> Parts {
        let constants = constants.iter();
        // bounded: the constants of one finite program.
        let positions: Vec<_> = constants
            .map(|term| self.constants.position(term.clone()))
            .collect();
        let moved = |rules: &Vec<Rule<usize>>| {
            let rules = rules.iter().map(|rule| rule.with(&positions));
            rules.collect()
        };
        Parts {
            facts: moved(&parts.facts),
            strata: parts.strata.iter().map(moved).collect(),
        }
    }
}
/// Rules of one program in terms of another one.
pub(super) struct Parts {
    // bounded: as those of the program.
    pub facts: Vec<Rule<usize>>,
    // bounded: as those of the program.
    pub strata: Vec<Vec<Rule<usize>>>,
}
impl<T> Rule<T> {
    pub(crate) const fn has_negation(&self) -> bool {
        !self.negations.is_empty()
    }
    /// Give the relations of the program new places.
    fn move_relations(&mut self, places: &[usize]) {
        let negated = self.negations.iter_mut().map(|negation| &mut negation.atom);
        let atoms = self.premises.iter_mut().chain(negated);
        for atom in atoms.chain([&mut self.head]) {
            if let Relation::Own(place) | Relation::Group(place) | Relation::Path(place) =
                &mut atom.relation
            {
                *place = places[*place];
            }
        }
    }
}
