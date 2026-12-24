//! In which order the classes of each list are asked for, and which one is read first.
use super::{
    super::run::Run,
    classes::Classes,
    drives::{Drive, Drives},
};
use crate::{
    engine::id::Id,
    reasoning::{KeptList, ListRound, TripleSource},
};
use std::{io, ops::Range, sync::Arc};

/// The lists of a round, as every worker needs them.
pub(super) struct Plan {
    pub rdf_type: Id,
    /// Facts that the rules must not read.
    // bounded: pairs of mapped datatypes of the finite catalogue.
    pub hidden: Arc<[[Id; 3]]>,
    pub classes: Classes,
    // bounded: one per list that is kept.
    lists: Vec<Intersection>,
    /// The classes of each list, those with the fewest members first.
    // bounded: the members of the lists that are kept.
    tests: Vec<u32>,
    /// Every run of the view.
    pub runs: Vec<Arc<Run>>,
}
struct Intersection {
    class: Id,
    /// Its part of [`Plan::tests`].
    tests: Range<usize>,
}
/// What to read for a list.
struct Start {
    /// The rows of the class with the fewest members, or only added rows.
    whole: bool,
}

impl Plan {
    /// A plan, and what to read for it: whole classes, and the added members of classes.
    pub async fn new<P: TripleSource<Term = Id>>(
        round: &ListRound<'_, P>,
        lists: &[KeptList<'_, Id>],
        runs: Vec<Arc<Run>>,
        added: Option<Vec<Arc<Run>>>,
    ) -> io::Result<(Self, [Drives; 2])> {
        let classes = Classes::of(round.rdf_type, lists);
        let new = match &added {
            Some(added) => Some(classes.count(added, |_| true).await?),
            None => None,
        };
        let mut plan = Self {
            rdf_type: round.rdf_type,
            hidden: round.hidden.clone(),
            classes,
            lists: Vec::new(),
            tests: Vec::new(),
            runs,
        };
        plan.add(lists, new.as_deref());
        let mut wanted = vec![false; plan.classes.len()];
        for class in &plan.tests {
            wanted[*class as usize] = true;
        }
        let all = plan.classes.count(&plan.runs, |class| wanted[class]);
        let all = all.await?;
        let mut whole = Drives::new(plan.runs.clone(), 1);
        let mut changed = Drives::new(added.unwrap_or_default(), 0);
        for place in 0..plan.lists.len() {
            let Some(start) = plan.start(place, &all, new.as_deref()) else {
                continue;
            };
            let list = place as u32;
            let tests = &plan.tests[plan.lists[place].tests.clone()];
            if start.whole {
                whole.add(Drive {
                    class: tests[0],
                    list,
                });
                continue;
            }
            let has_new = |class: &&u32| new.as_ref().is_some_and(|new| new[**class as usize] > 0);
            for class in tests.iter().filter(has_new) {
                changed.add(Drive {
                    class: *class,
                    list,
                });
            }
        }
        whole.finish(all);
        changed.finish(new.unwrap_or_default());
        Ok((plan, [whole, changed]))
    }
    /// Take in the lists that can have a new member, given the added members of classes.
    fn add(&mut self, lists: &[KeptList<'_, Id>], new: Option<&[u64]>) {
        for list in lists {
            let start = self.tests.len();
            let places = list.members.iter().map(|class| self.classes.place(*class));
            self.tests.extend(places);
            let tests = &mut self.tests[start..];
            if new.is_some_and(|new| tests.iter().all(|class| new[*class as usize] == 0)) {
                self.tests.truncate(start);
                continue;
            }
            // A class can be in the list several times.
            tests.sort_unstable();
            let mut kept = 0;
            for place in 0..tests.len() {
                if place == 0 || tests[place] != tests[kept - 1] {
                    tests[kept] = tests[place];
                    kept += 1;
                }
            }
            self.tests.truncate(start + kept);
            self.lists.push(Intersection {
                class: list.axiom[0],
                tests: start..start + kept,
            });
        }
    }
    /// Order the classes of a list, and choose what to read. `None` if one has no member.
    fn start(&mut self, list: usize, all: &[u64], new: Option<&[u64]>) -> Option<Start> {
        let tests = &mut self.tests[self.lists[list].tests.clone()];
        tests.sort_unstable_by_key(|class| (all[*class as usize], *class));
        let fewest = all[tests[0] as usize];
        let changed = |new: &[u64]| tests.iter().map(|class| new[*class as usize]).sum();
        let new: Option<u64> = new.map(changed);
        (fewest > 0).then(|| Start {
            whole: new.is_none_or(|new| fewest <= new),
        })
    }
    /// The class to ask for after `done` others, or `None` if there is no further one.
    pub fn test(&self, list: u32, done: usize) -> Option<u32> {
        let tests = &self.tests[self.lists[list as usize].tests.clone()];
        tests.get(done).copied()
    }
    /// The class that the members of every class of a list are in.
    pub fn class(&self, list: u32) -> Id {
        self.lists[list as usize].class
    }
    pub fn hides(&self, class: u32, thing: u64) -> bool {
        !self.hidden.is_empty() && {
            let [_, class, thing] = self.classes.key(class, thing).fields();
            let [class, thing] = [class, thing].map(Id::from_number);
            self.hidden.contains(&[thing, self.rdf_type, class])
        }
    }
}
