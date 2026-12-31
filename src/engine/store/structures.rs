//! What the triple terms of a graph are made of, for rules that look into them.
use super::{
    Env,
    equality::{Classes, Ranks},
    graph::Graph,
    key::{Key, KeyRange, Order},
    lexicon::TermSession,
    named::Named,
    relation::Relation,
    run::{KeySession, Keys},
};
use crate::{
    engine::id::{Id, TermClass},
    reasoning::program::{self, Atom, Rule, Slot},
};
use sort_governor::ColumnRun;
use std::{borrow::Cow, collections::BTreeSet, io, sync::Arc};

/// Triple terms, sorted.
type Terms = ColumnRun<[u64; 1], 1, Env>;

/// What a row says about a triple term. It has the place of the predicate.
///
/// A triple term `t` has one row `t, Structure, w`, and `w` has a row for each component.
/// The name `w` belongs to `t` alone and is no term, so it stays when equality makes `t`
/// the same as another triple term. The components of the two are then never mixed.
///
/// The rows are found from both sides: the components of a term, and the terms with a
/// component. So a rule does not have to read each triple term to find those that match.
#[derive(Clone, Copy)]
enum Part {
    Structure = 1,
    Subject,
    Predicate,
    Object,
}
impl Part {
    const COMPONENTS: [Self; 3] = [Self::Subject, Self::Predicate, Self::Object];
    fn id(self) -> Id {
        Self::name(self as u64).expect("the first ordinals fit in an identifier")
    }
    fn name(ordinal: u64) -> Option<Id> {
        Id::new(ordinal, TermClass::Structure)
    }
    fn structure_of(term: Id) -> Id {
        Self::name(term.ordinal()).expect("the term has the same ordinal")
    }
    /// The row that each known triple term has.
    fn structure(term: Id) -> Key {
        Key::new(
            Order::Pos,
            [term, Self::Structure.id(), Self::structure_of(term)],
        )
    }
    /// The rows of a triple term with these components.
    fn rows(term: Id, components: [Id; 3]) -> [Key; 4] {
        let structure = Self::structure_of(term);
        let row = |s, part: Self, o| Key::new(Order::Pos, [s, part.id(), o]);
        let [subject, predicate, object] = components;
        [
            Self::structure(term),
            row(structure, Self::Subject, subject),
            row(structure, Self::Predicate, predicate),
            row(structure, Self::Object, object),
        ]
    }
}

/// A row of a relation of groups. It has one row for each value: a name for the group, which is
/// no term, then the column, and the value.
///
/// These rows are among those of triple terms, and sorted, joined and renamed with them. No
/// premise can confuse them, since the columns are other ones than the parts of triple terms.
#[derive(Clone, Copy)]
pub(super) struct Column {
    relation: usize,
    /// `None` for a relation without values, of which the only row says that it is there.
    place: Option<usize>,
}
impl Column {
    /// Before it are the parts of triple terms.
    const FIRST: u64 = 16;
    const MOST: u64 = 1 << 16;
    fn id(self) -> Id {
        let place = self.place.map_or(0, |place| place as u64 + 1);
        assert!(place < Self::MOST, "a rule has fewer variables than this");
        let ordinal = Self::FIRST + self.relation as u64 * Self::MOST + place;
        Part::name(ordinal).expect("a program has fewer groups than there are identifiers")
    }
    /// The rows of the group with this number.
    pub fn rows(relation: usize, number: u64, values: &[Id]) -> io::Result<Vec<Key>> {
        let group = Part::name(number).ok_or_else(|| io::Error::other("too many groups"))?;
        let row = |place, value| {
            let column = Self { relation, place }.id();
            Key::new(Order::Pos, [group, column, value])
        };
        if values.is_empty() {
            return Ok(vec![row(None, group)]);
        }
        let values = values.iter().enumerate();
        Ok(values
            .map(|(place, value)| row(Some(place), *value))
            .collect())
    }
    /// The row of a path from one node to another. It needs no name, since there are two values
    /// only.
    pub fn path(relation: usize, [from, to]: [Id; 2]) -> Key {
        let place = None;
        Key::new(Order::Pos, [from, Self { relation, place }.id(), to])
    }
    /// All rows of a relation.
    pub fn all(relation: usize) -> KeyRange {
        let id = |place| Self { relation, place }.id().number();
        let last = usize::try_from(Self::MOST - 2).expect("the number of columns is small");
        KeyRange {
            first: KeyRange::prefix(&[id(None)]).first,
            last: KeyRange::prefix(&[id(Some(last))]).last,
        }
    }
    /// The premises for these rows.
    fn premises(relation: usize, group: Slot<Id>, slots: &[Slot<Id>]) -> Vec<Atom<Id>> {
        let atom = |place, value| Atom {
            relation: program::Relation::TripleTerm,
            slots: vec![group, Slot::Constant(Self { relation, place }.id()), value],
        };
        if slots.is_empty() {
            return vec![atom(None, group)];
        }
        let slots = slots.iter().enumerate();
        slots
            .map(|(place, slot)| atom(Some(place), *slot))
            .collect()
    }
}

impl Rule<Id> {
    /// The same rule over rows of three fields: a premise about a triple term becomes four,
    /// for the rows that [`Graph::open_triple_terms`] makes, and one about a group becomes one
    /// for each [`Column`]. The two ends of a path are in one row.
    pub(super) fn over_rows(&self) -> Cow<'_, Self> {
        if !self.reads_triple_terms() && !self.reads_groups() {
            return Cow::Borrowed(self);
        }
        let mut variables = self.variables;
        // bounded: four for each premise of one finite rule.
        let mut premises = Vec::with_capacity(4 * self.premises.len());
        for premise in &self.premises {
            if let program::Relation::Group(relation) = premise.relation {
                let group = Slot::Variable(variables);
                variables += 1;
                premises.extend(Column::premises(relation, group, &premise.slots));
                continue;
            }
            if let program::Relation::Path(relation) = premise.relation {
                let [from, to] = *premise.fields::<2>();
                let place = None;
                premises.push(Atom {
                    relation: program::Relation::TripleTerm,
                    slots: vec![from, Slot::Constant(Column { relation, place }.id()), to],
                });
                continue;
            }
            if premise.relation != program::Relation::TripleTerm {
                premises.push(premise.clone());
                continue;
            }
            let [term, components @ ..] = *premise.fields::<4>();
            let structure = Slot::Variable(variables);
            variables += 1;
            let atom = |subject, part: Part, object| Atom {
                relation: program::Relation::TripleTerm,
                slots: vec![subject, Slot::Constant(part.id()), object],
            };
            premises.push(atom(term, Part::Structure, structure));
            let components = Part::COMPONENTS.into_iter().zip(components);
            premises.extend(components.map(|(part, component)| atom(structure, part, component)));
        }
        Cow::Owned(Self {
            premises,
            variables,
            ..self.clone()
        })
    }
}

impl Graph {
    /// Look up what each triple term of the graph is made of, at any depth, and also those
    /// that the rule files name, if a rule asks. This is done once, before the rules run.
    /// It also notes which facts the input has, if a rule asks for that.
    /// Those that rules make are added by [`Self::open_new_triple_terms`].
    pub async fn open_triple_terms(&mut self) -> io::Result<()> {
        let named = self.handle.0.named.get();
        if named.is_some_and(|named| named.groups) {
            self.structures = Some(Relation::default());
        }
        if named.is_some_and(|named| named.input) {
            // Runs do not change, so these are the same ones and take no space.
            let env = self.env().clone();
            let mut input = Relation::default();
            for keys in self.stated().runs.iter() {
                input.push(&env, keys.clone()).await?;
            }
            self.input = Some(input);
        }
        let named = named.filter(|named| named.opens);
        let Some(named) = named.map(Named::triple_terms) else {
            return Ok(());
        };
        self.settle().await?;
        let env = self.env().clone();
        let mut found: TermSession = env.sort();
        found.extend(&Self::triple_terms(named.into_iter())).await?;
        for (_, keys) in self.relation.runs() {
            let mut rows = keys.cursor();
            while let Some(keys) = rows.next().await? {
                let terms = keys.iter().flat_map(|key| key.triple(Order::Pos));
                found.extend(&Self::triple_terms(terms)).await?;
            }
        }
        let rows = self.open_all(found).await?;
        let mut structures = Relation::default();
        structures.push(&env, rows).await?;
        self.structures = Some(structures);
        Ok(())
    }
    /// The same for the triple terms in new facts, if rules make some and look into them.
    pub(super) async fn open_new_triple_terms(&mut self, facts: &Keys) -> io::Result<()> {
        let named = self.handle.0.named.get();
        let makes_some = named.is_some_and(|named| named.opens && named.made.triple_terms);
        if !makes_some || self.structures.is_none() {
            return Ok(());
        }
        let env = self.env().clone();
        let mut found: TermSession = env.sort();
        let mut rows = facts.cursor();
        while let Some(keys) = rows.next().await? {
            let terms = keys.iter().flat_map(|key| key.triple(Order::Pos));
            found.extend(&Self::triple_terms(terms)).await?;
        }
        let rows = self.open_all(found).await?;
        if rows.is_empty() {
            return Ok(());
        }
        // The dictionary has the terms as they were made, and some have a representative.
        let rows = match self.classes().and_then(Classes::renames) {
            Some(renames) => {
                let mut new = Relation::default();
                new.push(&env, rows).await?;
                let limit = Ranks::table_limit(&env);
                new.rename_beside(&env, renames, limit).await?;
                let mut all: KeySession = env.sort();
                for (_, keys) in new.runs() {
                    all.push_run(keys);
                }
                all.finish().await?
            }
            None => rows,
        };
        if let Some(structures) = &mut self.structures {
            let mut new = structures.others(env.sort());
            new.push_run(rows);
            structures.push(&env, new.finish().await?).await?;
        }
        Ok(())
    }
    /// Leave the literals that no triple term in these facts has, if a rule looks into them.
    /// Nothing else can read the triple terms of this graph after that.
    pub(super) async fn keep_unopened(
        &mut self,
        facts: impl Iterator<Item = &Keys>,
        literals: &mut BTreeSet<u64>,
    ) -> io::Result<()> {
        let named = self.handle.0.named.get();
        if literals.is_empty() || !named.is_some_and(|named| named.opens) {
            return Ok(());
        }
        // Those that rules made can be in a fact that is gone, so all are opened again.
        self.structures = None;
        let mut found: TermSession = self.env().sort();
        for keys in facts {
            let mut rows = keys.cursor();
            while let Some(keys) = rows.next().await? {
                let terms = keys.iter().flat_map(|key| key.triple(Order::Pos));
                found.extend(&Self::triple_terms(terms)).await?;
            }
        }
        let mut rows = self.open_all(found).await?.cursor();
        while let Some(rows) = rows.next().await? {
            for key in rows {
                literals.remove(&key.fields()[1]);
            }
        }
        Ok(())
    }
    /// The rows of some triple terms and of those in them, without the ones that are known.
    async fn open_all(&self, mut found: TermSession) -> io::Result<Keys> {
        let env = self.env();
        // bounded: one run for each level of nesting, which `--max-depth` limits.
        let mut opened: Vec<Terms> = Vec::new();
        let mut rows: KeySession = env.sort();
        loop {
            let level = found.finish().await?;
            if level.is_empty() {
                break;
            }
            opened.push(level.clone());
            found = env.sort();
            for terms in &opened {
                found = found.without(terms.clone());
            }
            self.open(&level, &mut rows, &mut found).await?;
        }
        Ok(rows.finish().await?)
    }
    /// Add the rows of some triple terms, and find the ones in them.
    async fn open(
        &self,
        terms: &Terms,
        rows: &mut KeySession,
        found: &mut TermSession,
    ) -> io::Result<()> {
        let lexicon = &self.handle.0.lexicon;
        let mut terms = terms.cursor();
        while let Some(mut group) = lexicon.next_group(&mut terms).await? {
            if let Some(known) = &self.structures {
                let mut new = Vec::with_capacity(group.len());
                for term in group {
                    if !known.contains(Part::structure(term)).await? {
                        new.push(term);
                    }
                }
                group = new;
            }
            let components = lexicon.components_of(&group).await?;
            let new = group.iter().zip(&components);
            // bounded: four for each term of the group.
            let new: Vec<_> = new.flat_map(|(term, of)| Part::rows(*term, *of)).collect();
            rows.extend(&new).await?;
            let inner = components.into_iter().flatten();
            found.extend(&Self::triple_terms(inner)).await?;
        }
        Ok(())
    }
    /// The triple terms among some terms, without repeating the last one.
    fn triple_terms(terms: impl Iterator<Item = Id>) -> Vec<[u64; 1]> {
        // bounded: the given terms, which are those of one block at most.
        let mut found: Vec<_> = terms
            .filter(|term| term.class() == TermClass::Triple)
            .map(|term| [term.number()])
            .collect();
        found.dedup();
        found
    }
}
impl Relation {
    /// Replace terms by their representatives in rows that are no facts by themselves: those
    /// about triple terms, and which facts the input has. The changed rows count as new, since
    /// rules match them in another way.
    pub(super) async fn rename_beside(
        &mut self,
        env: &Arc<Env>,
        renames: &super::equality::Pairs,
        limit: usize,
    ) -> io::Result<()> {
        let none: Keys = env.sort_few().finish().await?;
        let moved = self.rename(env, renames, none, limit).await?;
        self.push(env, moved).await
    }
}
