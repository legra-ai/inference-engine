//! The order in which the rules of a program run.
use super::{Relation, Rule, Slot};

/// The rules of a program over the terms of one store, in the order of its strata.
#[derive(Eq, PartialEq)]
pub(crate) struct Stages<T> {
    /// Rules for the relations of the program itself.
    // bounded: as those of the program.
    defining: Vec<Rule<T>>,
    /// The rules that conclude facts.
    // bounded: as those of the program.
    concluding: Vec<Rule<T>>,
    /// For each stratum, where its rules end in the two lists.
    // bounded: at most one per rule, and one more.
    ends: Vec<[usize; 2]>,
    goes_on: bool,
}
/// The rules that run together until nothing new follows.
pub(crate) struct Stage<'a, T> {
    /// Rules for the relations that the others negate. They come first in each round, so
    /// that a `NOT` sees what follows from the same facts.
    pub defining: Group<'a, T>,
    pub concluding: Group<'a, T>,
    /// Every rule that defines a relation of the program, also if its stratum is over.
    pub definitions: &'a [Rule<T>],
}
/// Some rules of a stage.
pub(crate) struct Group<'a, T> {
    /// Those that already ran in the stage before, to its end.
    pub settled: &'a [Rule<T>],
    pub new: &'a [Rule<T>],
    /// Both.
    pub all: &'a [Rule<T>],
}
impl<T> Stages<T> {
    pub fn new(strata: impl Iterator<Item = Vec<Rule<T>>>, goes_on: bool) -> Self {
        let mut stages = Self {
            defining: Vec::new(),
            concluding: Vec::new(),
            ends: Vec::new(),
            goes_on,
        };
        for rules in strata {
            let (defining, concluding): (Vec<_>, Vec<_>) =
                rules.into_iter().partition(|rule| rule.defines().is_some());
            stages.defining.extend(defining);
            stages.concluding.extend(concluding);
            let ends = [stages.defining.len(), stages.concluding.len()];
            stages.ends.push(ends);
        }
        stages
    }
    pub fn iter(&self) -> impl Iterator<Item = Stage<'_, T>> {
        (0..self.ends.len()).map(|place| self.stage(place))
    }
    pub const fn len(&self) -> usize {
        self.ends.len()
    }
    /// One stage. There is none after the last, not even an empty one.
    pub fn stage(&self, place: usize) -> Stage<'_, T> {
        let [defined, concluded] = match place {
            0 => [0, 0],
            place => self.ends[place - 1],
        };
        let [defining, concluding] = self.ends[place];
        Stage {
            defining: Group::of(&self.defining, defined, defining, self.goes_on),
            concluding: Group::of(&self.concluding, concluded, concluding, self.goes_on),
            definitions: &self.defining,
        }
    }
    /// All rules, whatever their stratum.
    pub fn rules(&self) -> impl Iterator<Item = &Rule<T>> {
        self.defining.iter().chain(&self.concluding)
    }
    pub fn into_rules(self) -> impl Iterator<Item = Rule<T>> {
        self.defining.into_iter().chain(self.concluding)
    }
}
impl<'a, T> Stage<'a, T> {
    /// Some positive rules that all have read the same.
    pub const fn of(rules: &'a [Rule<T>]) -> Self {
        Self {
            defining: Group::settled(&[]),
            concluding: Group::settled(rules),
            definitions: &[],
        }
    }
}
impl<T> Stage<'_, T> {
    /// Whether its rules find where paths lead. Some of these read what others of them find.
    pub fn follows_paths(&self) -> bool {
        let mut rules = self.defining.all.iter();
        rules.any(|rule| matches!(rule.head.relation, Relation::Path(_)))
    }
}
impl<'a, T> Group<'a, T> {
    const fn settled(rules: &'a [Rule<T>]) -> Self {
        Self {
            settled: rules,
            new: &[],
            all: rules,
        }
    }
    fn of(rules: &'a [Rule<T>], start: usize, end: usize, goes_on: bool) -> Self {
        let first = if goes_on { 0 } else { start };
        Self {
            settled: &rules[first..start],
            new: &rules[start..end],
            all: &rules[first..end],
        }
    }
}
impl<T> Rule<T> {
    /// The rule that defines a relation of the program. Each has exactly one, but for a path.
    pub fn definition(definitions: &[Self], relation: Relation) -> &Self {
        let mut rules = definitions.iter();
        let found = rules.find(|rule| rule.head.relation == relation);
        found.expect("a program has the rules for its own relations")
    }
}
impl<T: Clone> Rule<T> {
    /// This rule, for one row of the relation that it defines: the variables of the head
    /// have these values. Each position of the head has a variable of its own.
    pub fn for_row(&self, row: &[Slot<T>], first_free: usize) -> Self {
        // bounded: the variables of one finite rule.
        let mut names: Vec<_> = (first_free..first_free + self.variables)
            .map(Slot::Variable)
            .collect();
        for (slot, value) in self.head.slots.iter().zip(row) {
            if let Slot::Variable(variable) = slot {
                names[*variable] = value.clone();
            }
        }
        let renamed = |slot: &Slot<T>| match slot {
            Slot::Variable(variable) => names[*variable].clone(),
            Slot::Constant(_) => slot.clone(),
        };
        let mut rule = self.clone();
        let given = |variable| {
            let mut slots = self.head.slots.iter();
            slots.any(|slot| matches!(slot, Slot::Variable(own) if *own == variable))
        };
        let calculations = self.calculations.iter().cloned();
        rule.calculations = calculations
            .map(|calculation| calculation.with_known(given).map(&mut |slot| renamed(slot)))
            .collect();
        for atom in rule.premises.iter_mut().chain([&mut rule.head]) {
            for slot in &mut atom.slots {
                if let Slot::Variable(variable) = slot {
                    *slot = names[*variable].clone();
                }
            }
        }
        rule.variables = first_free + self.variables;
        rule
    }
}
