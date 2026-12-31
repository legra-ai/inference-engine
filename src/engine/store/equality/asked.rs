//! Which of the literals that rules name a graph has.
//!
//! A rule can ask for `01` in a graph that has `1`. For the rules these are one term. But the
//! graph has only one of the two spellings, so nothing that is written about it has the other.
use super::{
    super::{
        graph::Graph,
        key::{Key, Order},
        named::Named,
        service::Handle,
        texts::TextReader,
    },
    Drafted, DraftedRow, Pairs,
};
use crate::{
    engine::id::Id,
    reasoning::{Evidence, RuleReference},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

/// The literals that rules name, for one graph.
#[derive(Default)]
pub(in crate::engine::store) struct Asked(Mutex<Places>);
#[derive(Default)]
struct Places {
    /// Whether the graph has a literal, for those about which that is known. A literal is only
    /// looked for once another one has its value: before that nothing depends on it.
    // bounded: the constants of one finite program.
    known: BTreeMap<u64, bool>,
    /// The literals of the graph that have the value of another one, each after the first with
    /// that value. As the graph was before any of them was replaced.
    of_graph: Option<Pairs>,
    /// While drafts of the graph run, those that one of them had when it was looked at. It can
    /// have them from a conclusion that is gone later.
    // bounded: as `known`.
    on_drafts: Option<BTreeSet<u64>>,
}
impl Asked {
    fn places(&self) -> MutexGuard<'_, Places> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Find out which of some named literals the graph has. Each comes after the first literal
    /// with its value, as in `of_graph`.
    ///
    /// Later calls only add literals that no other one was equal to before. Nothing stood for
    /// these until now, so the rows of the graph still tell.
    pub(super) async fn look(&self, of_graph: &Pairs, named: &[[u64; 2]]) -> io::Result<()> {
        for row in named {
            if self.places().known.contains_key(&row[1]) {
                continue;
            }
            let is_there = of_graph.range(*row..=*row).fill().await?.is_some();
            let mut places = self.places();
            places.known.insert(row[1], is_there);
            if let Some(found) = places.on_drafts.as_mut().filter(|_| is_there) {
                found.insert(row[1]);
            }
        }
        let mut places = self.places();
        places.of_graph.get_or_insert_with(|| of_graph.clone());
        Ok(())
    }
    /// A rule wrote this literal, so the graph has it now.
    pub(super) fn write(&self, literal: u64) {
        self.places().known.insert(literal, true);
    }
    /// The graph does not have these after all.
    pub(super) fn lose(&self, literals: &BTreeSet<u64>) {
        let lost = literals.iter().map(|literal| (*literal, false));
        self.places().known.extend(lost);
    }
    /// A draft of the graph runs now.
    pub(super) fn begin_draft(&self) {
        self.places().on_drafts.get_or_insert_default();
    }
    /// No other draft follows. Returns the literals that one of them had when it was looked at.
    pub(super) fn end_drafts(&self) -> BTreeSet<u64> {
        self.places().on_drafts.take().unwrap_or_default()
    }
    /// The same for terms that were calculated, as far as rules name them.
    pub(super) fn write_calculated(&self, terms: impl Iterator<Item = u64>, named: &Named) {
        let literals = terms.filter(|term| named.literals().contains(&Id::from_number(*term)));
        literals.for_each(|literal| self.write(literal));
    }
    /// The literals that only a rule has.
    pub(super) fn absent(&self) -> BTreeSet<u64> {
        let places = self.places();
        let absent = places.known.iter().filter(|(_, is_there)| !**is_there);
        absent.map(|(literal, _)| *literal).collect()
    }
}

/// What gets to know the literals that rules write.
#[derive(Clone)]
pub(in crate::engine::store) enum WrittenTo {
    Graph(Arc<Asked>),
    Draft(Arc<Drafted>),
}
/// The literals in the conclusion of a rule, for a graph to which the rule is applied.
pub(in crate::engine::store) struct Written {
    to: WrittenTo,
    // bounded: the terms of one conclusion.
    literals: Vec<u64>,
    /// Whether the graph knows.
    is_known: AtomicBool,
}
impl Written {
    /// `None` if the conclusion has no such literal.
    pub fn of(rule: RuleReference, to: &WrittenTo, named: &Named) -> Option<Self> {
        let literals = named.concluded(rule);
        (!literals.is_empty()).then(|| Self {
            to: to.clone(),
            literals: literals.iter().map(|literal| literal.number()).collect(),
            is_known: AtomicBool::new(false),
        })
    }
    /// The rule has concluded this. `told` gets rows for [`Self::keep`].
    pub fn tell(&self, triple: [Id; 3], told: &mut Vec<DraftedRow>) {
        let literals = self.literals.iter();
        match &self.to {
            WrittenTo::Graph(asked) => {
                if !self.is_known.swap(true, Ordering::Relaxed) {
                    literals.for_each(|one| asked.write(*one));
                }
            }
            WrittenTo::Draft(_) => {
                let [p, o, s] = Key::new(Order::Pos, triple).fields();
                told.extend(literals.map(|one| [p, o, s, *one]));
            }
        }
    }
    /// Take what rules of one round told.
    pub async fn keep(&self, told: &mut Vec<DraftedRow>) -> io::Result<()> {
        match &self.to {
            WrittenTo::Graph(_) => Ok(()),
            WrittenTo::Draft(drafted) => drafted.keep(told).await,
        }
    }
}

impl Graph {
    /// A fact that comes with the rules is in this graph now, with its literals.
    pub fn tell_data(&self, evidence: &Evidence<Id>) {
        let rule = RuleReference::Data;
        if matches!(evidence, Evidence::Rule { rule: found, .. } if *found == rule)
            && let (Some(classes), Some(named)) = (self.classes(), self.handle.0.named.get())
        {
            let literals = named.concluded(rule).iter();
            literals.for_each(|literal| classes.asked().write(literal.number()));
        }
    }
}
impl Handle {
    /// The spelling to show for a term while its graph is not complete: another one with the
    /// value that the graph has, if only a rule has this one.
    pub async fn spelling_in_graph(&self, term: Id) -> io::Result<Id> {
        let asked = self.0.named.get().and_then(Named::asked);
        let (Some(asked), Some(spelled)) = (asked, self.spelled()) else {
            return Ok(term);
        };
        let of_graph = {
            let places = asked.places();
            let is_absent = places.known.get(&term.number()) == Some(&false);
            places.of_graph.clone().filter(|_| is_absent)
        };
        let (Some(of_graph), Some(first)) = (of_graph, spelled.first(term.number()).await?) else {
            return Ok(term);
        };
        let mut reader = TextReader::new(self.0.lexicon.texts());
        let mut best: Option<(String, Id)> = None;
        let mut rows = of_graph.range([first, 0]..=[first, u64::MAX]);
        while let Some(rows) = rows.next().await? {
            for [_, other] in rows {
                let other = Id::from_number(*other);
                let text = reader.get(other).await?;
                if best.as_ref().is_none_or(|(known, _)| text < known.as_str()) {
                    best = Some((text.to_owned(), other));
                }
            }
        }
        Ok(best.map_or(term, |(_, other)| other))
    }
}
